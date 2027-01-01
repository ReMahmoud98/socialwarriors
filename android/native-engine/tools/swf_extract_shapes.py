#!/usr/bin/env python3
"""Extract non-executable SWF vector shape geometry and fill styles to JSON.

Supports DefineShape/2/3/4 solid fills, straight edges, quadratic curves, line styles,
gradient descriptors, and bitmap-fill descriptors. Unsupported paint modes are retained
as metadata instead of being guessed or silently converted. Coordinates stay in twips.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import struct
from collections import defaultdict, deque
from pathlib import Path
from typing import Any

from swf_extract_bitmaps import (MAX_DEPTH, MAX_TAGS, _atomic_write_text, _read_swf_file,
                                 _rect_bytes, _swf_body, _tags)

MAX_SHAPES = 100_000
MAX_EDGES_PER_SHAPE = 100_000
MAX_TOTAL_EDGES = 200_000
MAX_OUTPUT_BYTES = 96 * 1024 * 1024
SHAPE_TAGS = {2: 1, 22: 2, 32: 3, 83: 4}
MORPH_SHAPE_TAGS = {46, 84}


class ShapeError(ValueError):
    pass


class BitReader:
    def __init__(self, data: bytes, offset: int = 0):
        self.data = data
        self.bit = offset * 8

    def read(self, count: int) -> int:
        if count < 0 or self.bit + count > len(self.data) * 8:
            raise ShapeError("truncated SWF shape bit field")
        value = 0
        for _ in range(count):
            value = (value << 1) | ((self.data[self.bit >> 3] >> (7 - (self.bit & 7))) & 1)
            self.bit += 1
        return value

    def signed(self, count: int) -> int:
        value = self.read(count)
        if count and value & (1 << (count - 1)):
            value -= 1 << count
        return value

    def align(self) -> None:
        self.bit = (self.bit + 7) & ~7

    @property
    def offset(self) -> int:
        self.align()
        return self.bit // 8


def read_rect(reader: BitReader) -> dict[str, int]:
    n = reader.read(5)
    if n > 31:
        raise ShapeError("invalid SWF RECT bit width")
    result = {
        "xmin": reader.signed(n) if n else 0,
        "xmax": reader.signed(n) if n else 0,
        "ymin": reader.signed(n) if n else 0,
        "ymax": reader.signed(n) if n else 0,
    }
    reader.align()
    if result["xmax"] < result["xmin"] or result["ymax"] < result["ymin"]:
        raise ShapeError("inverted SWF shape bounds")
    return result


def read_matrix(reader: BitReader) -> dict[str, Any]:
    reader.align()
    scale_x = scale_y = 1.0
    rotate_0 = rotate_1 = 0.0
    if reader.read(1):
        n = reader.read(5)
        scale_x = reader.signed(n) / 65536.0
        scale_y = reader.signed(n) / 65536.0
    if reader.read(1):
        n = reader.read(5)
        rotate_0 = reader.signed(n) / 65536.0
        rotate_1 = reader.signed(n) / 65536.0
    n = reader.read(5)
    tx = reader.signed(n) if n else 0
    ty = reader.signed(n) if n else 0
    reader.align()
    return {
        "scale_x": scale_x, "scale_y": scale_y,
        "rotate_skew_0": rotate_0, "rotate_skew_1": rotate_1,
        "translate_x_twips": tx, "translate_y_twips": ty,
    }


def read_color(reader: BitReader, with_alpha: bool) -> dict[str, int]:
    reader.align()
    r, g, b = reader.read(8), reader.read(8), reader.read(8)
    a = reader.read(8) if with_alpha else 255
    return {"r": r, "g": g, "b": b, "a": a}


def read_ui8(reader: BitReader) -> int:
    reader.align()
    return reader.read(8)


def read_ui16(reader: BitReader) -> int:
    reader.align()
    offset = reader.offset
    if offset + 2 > len(reader.data):
        raise ShapeError("truncated SWF UI16")
    value = struct.unpack_from("<H", reader.data, offset)[0]
    reader.bit = (offset + 2) * 8
    return value


def read_si16(reader: BitReader) -> int:
    value = read_ui16(reader)
    return value - 0x10000 if value & 0x8000 else value


def read_fill_array(reader: BitReader, version: int, max_styles: int = 65535) -> list[dict[str, Any]]:
    reader.align()
    count = read_ui8(reader)
    if count == 0xFF and version >= 2:
        count = read_ui16(reader)
    if count > max_styles:
        raise ShapeError("shape fill-style count exceeds safety limit")
    fills: list[dict[str, Any]] = []
    rgba = version >= 3
    for _ in range(count):
        kind = read_ui8(reader)
        if kind == 0:
            fills.append({"type": "solid", "color": read_color(reader, rgba)})
        elif kind in (0x10, 0x12, 0x13):
            matrix = read_matrix(reader)
            reader.align()
            spread = reader.read(2)
            interpolation = reader.read(2)
            stops = reader.read(4)
            if stops == 0 or stops > 15:
                raise ShapeError("invalid SWF gradient stop count")
            records = []
            for _ in range(stops):
                ratio = read_ui8(reader)
                color = read_color(reader, rgba)
                records.append({"ratio": ratio, "color": color})
            gradient: dict[str, Any] = {
                "type": {0x10: "linear-gradient", 0x12: "radial-gradient",
                         0x13: "focal-gradient"}[kind],
                "matrix": matrix,
                "spread_mode": spread,
                "interpolation_mode": interpolation,
                "stops": records,
            }
            if kind == 0x13:
                reader.align()
                gradient["focal_point"] = read_si16(reader) / 256.0
            fills.append(gradient)
        elif 0x40 <= kind <= 0x43:
            bitmap_id = read_ui16(reader)
            matrix = read_matrix(reader)
            fills.append({
                "type": "bitmap-fill",
                "bitmap_id": bitmap_id,
                "mode": kind,
                "matrix": matrix,
            })
        else:
            raise ShapeError(f"unsupported SWF fill style type 0x{kind:02x}")
    return fills


def read_line_array(reader: BitReader, version: int, max_styles: int = 65535) -> list[dict[str, Any]]:
    reader.align()
    count = read_ui8(reader)
    if count == 0xFF and version >= 2:
        count = read_ui16(reader)
    if count > max_styles:
        raise ShapeError("shape line-style count exceeds safety limit")
    lines: list[dict[str, Any]] = []
    for _ in range(count):
        width = read_ui16(reader)
        if version < 4:
            lines.append({
                "width_twips": width,
                "color": read_color(reader, version >= 3),
                "style": "solid",
            })
            continue
        flags = reader.read(16)
        start_cap = (flags >> 14) & 0x03
        join = (flags >> 12) & 0x03
        has_fill = bool(flags & (1 << 11))
        no_hscale = bool(flags & (1 << 10))
        no_vscale = bool(flags & (1 << 9))
        pixel_hinting = bool(flags & (1 << 8))
        no_close = bool(flags & (1 << 2))
        end_cap = flags & 0x03
        line: dict[str, Any] = {
            "width_twips": width, "style": "line-style-2",
            "start_cap": start_cap, "join": join, "end_cap": end_cap,
            "no_horizontal_scale": no_hscale, "no_vertical_scale": no_vscale,
            "pixel_hinting": pixel_hinting, "no_close": no_close,
        }
        if join == 2:
            line["miter_limit"] = read_ui16(reader) / 256.0
        if has_fill:
            nested = read_fill_array_from_single(reader, version)
            line["fill"] = nested
        else:
            line["color"] = read_color(reader, True)
        lines.append(line)
    return lines


def read_fill_array_from_single(reader: BitReader, version: int) -> dict[str, Any]:
    reader.align()
    kind = read_ui8(reader)
    if kind == 0:
        return {"type": "solid", "color": read_color(reader, True)}
    if kind in (0x10, 0x12, 0x13):
        matrix = read_matrix(reader)
        reader.align()
        spread, interpolation, count = reader.read(2), reader.read(2), reader.read(4)
        if count == 0 or count > 15:
            raise ShapeError("invalid SWF line gradient stop count")
        stops = []
        for _ in range(count):
            stops.append({"ratio": read_ui8(reader), "color": read_color(reader, True)})
        result = {
            "type": {0x10: "linear-gradient", 0x12: "radial-gradient",
                     0x13: "focal-gradient"}[kind],
            "matrix": matrix, "spread_mode": spread,
            "interpolation_mode": interpolation, "stops": stops,
        }
        if kind == 0x13:
            result["focal_point"] = read_si16(reader) / 256.0
        return result
    if 0x40 <= kind <= 0x43:
        return {"type": "bitmap-fill", "bitmap_id": read_ui16(reader),
                "mode": kind, "matrix": read_matrix(reader)}
    raise ShapeError(f"unsupported SWF line fill type 0x{kind:02x}")


def point_key(point: tuple[int, int]) -> tuple[int, int]:
    return point


def stitch_edges(edges: list[dict[str, Any]]) -> list[list[list[Any]]]:
    """Join fill-boundary edges into contours in linear time."""
    adjacency: dict[tuple[int, int], deque[int]] = defaultdict(deque)
    for index, edge in enumerate(edges):
        adjacency[point_key(tuple(edge["start"]))].append(index)

    used: set[int] = set()
    contours: list[list[list[Any]]] = []
    for seed, first in enumerate(edges):
        if seed in used:
            continue
        used.add(seed)
        start = tuple(first["start"])
        current = tuple(first["end"])
        commands: list[list[Any]] = [["M", start[0], start[1]]]

        def append_edge(edge: dict[str, Any], end: tuple[int, int]) -> None:
            if edge["control"] is None:
                commands.append(["L", end[0], end[1]])
            else:
                control = edge["control"]
                commands.append(["Q", control[0], control[1], end[0], end[1]])

        append_edge(first, current)
        steps = 0
        while current != start and steps <= len(edges):
            candidates = adjacency.get(current)
            next_index = None
            while candidates:
                candidate = candidates.popleft()
                if candidate not in used:
                    next_index = candidate
                    break
            if next_index is None:
                break
            used.add(next_index)
            edge = edges[next_index]
            current = tuple(edge["end"])
            append_edge(edge, current)
            steps += 1
        if current == start:
            commands.append(["Z"])
        contours.append(commands)
    return contours


def read_morph_fill_array(reader: BitReader, max_styles: int = 65535) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    reader.align()
    count = read_ui8(reader)
    if count == 0xFF:
        count = read_ui16(reader)
    if count > max_styles:
        raise ShapeError("morph fill-style count exceeds safety limit")
    start_fills: list[dict[str, Any]] = []
    end_fills: list[dict[str, Any]] = []
    for _ in range(count):
        kind = read_ui8(reader)
        if kind == 0:
            start_fills.append({"type": "solid", "color": read_color(reader, True)})
            end_fills.append({"type": "solid", "color": read_color(reader, True)})
        elif kind in (0x10, 0x12, 0x13):
            start_matrix = read_matrix(reader)
            end_matrix = read_matrix(reader)
            reader.align()
            spread = reader.read(2)
            interpolation = reader.read(2)
            stops = reader.read(4)
            if stops == 0 or stops > 15:
                raise ShapeError("invalid SWF morph gradient stop count")
            start_stops = []
            end_stops = []
            for _ in range(stops):
                start_stops.append({"ratio": read_ui8(reader), "color": read_color(reader, True)})
                end_stops.append({"ratio": read_ui8(reader), "color": read_color(reader, True)})
            gtype = {0x10: "linear-gradient", 0x12: "radial-gradient", 0x13: "focal-gradient"}[kind]
            sg: dict[str, Any] = {
                "type": gtype, "matrix": start_matrix,
                "spread_mode": spread, "interpolation_mode": interpolation, "stops": start_stops,
            }
            eg: dict[str, Any] = {
                "type": gtype, "matrix": end_matrix,
                "spread_mode": spread, "interpolation_mode": interpolation, "stops": end_stops,
            }
            if kind == 0x13:
                reader.align()
                sg["focal_point"] = read_si16(reader) / 256.0
                eg["focal_point"] = read_si16(reader) / 256.0
            start_fills.append(sg)
            end_fills.append(eg)
        elif 0x40 <= kind <= 0x43:
            bitmap_id = read_ui16(reader)
            start_matrix = read_matrix(reader)
            end_matrix = read_matrix(reader)
            start_fills.append({"type": "bitmap-fill", "bitmap_id": bitmap_id, "mode": kind, "matrix": start_matrix})
            end_fills.append({"type": "bitmap-fill", "bitmap_id": bitmap_id, "mode": kind, "matrix": end_matrix})
        else:
            raise ShapeError(f"unsupported SWF morph fill style type 0x{kind:02x}")
    return start_fills, end_fills


def read_morph_fill_single(reader: BitReader) -> tuple[dict[str, Any], dict[str, Any]]:
    reader.align()
    kind = read_ui8(reader)
    if kind == 0:
        return (
            {"type": "solid", "color": read_color(reader, True)},
            {"type": "solid", "color": read_color(reader, True)},
        )
    if kind in (0x10, 0x12, 0x13):
        start_matrix = read_matrix(reader)
        end_matrix = read_matrix(reader)
        reader.align()
        spread, interpolation, stops = reader.read(2), reader.read(2), reader.read(4)
        if stops == 0 or stops > 15:
            raise ShapeError("invalid SWF morph line gradient stop count")
        start_stops, end_stops = [], []
        for _ in range(stops):
            start_stops.append({"ratio": read_ui8(reader), "color": read_color(reader, True)})
            end_stops.append({"ratio": read_ui8(reader), "color": read_color(reader, True)})
        gtype = {0x10: "linear-gradient", 0x12: "radial-gradient", 0x13: "focal-gradient"}[kind]
        sg: dict[str, Any] = {
            "type": gtype, "matrix": start_matrix,
            "spread_mode": spread, "interpolation_mode": interpolation, "stops": start_stops,
        }
        eg: dict[str, Any] = {
            "type": gtype, "matrix": end_matrix,
            "spread_mode": spread, "interpolation_mode": interpolation, "stops": end_stops,
        }
        if kind == 0x13:
            reader.align()
            sg["focal_point"] = read_si16(reader) / 256.0
            eg["focal_point"] = read_si16(reader) / 256.0
        return sg, eg
    if 0x40 <= kind <= 0x43:
        bitmap_id = read_ui16(reader)
        return (
            {"type": "bitmap-fill", "bitmap_id": bitmap_id, "mode": kind, "matrix": read_matrix(reader)},
            {"type": "bitmap-fill", "bitmap_id": bitmap_id, "mode": kind, "matrix": read_matrix(reader)},
        )
    raise ShapeError(f"unsupported SWF morph line fill type 0x{kind:02x}")


def read_morph_line_array(reader: BitReader, tag_code: int, max_styles: int = 65535) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    reader.align()
    count = read_ui8(reader)
    if count == 0xFF:
        count = read_ui16(reader)
    if count > max_styles:
        raise ShapeError("morph line-style count exceeds safety limit")
    start_lines: list[dict[str, Any]] = []
    end_lines: list[dict[str, Any]] = []
    for _ in range(count):
        start_width = read_ui16(reader)
        end_width = read_ui16(reader)
        if tag_code == 46:
            sc = read_color(reader, True)
            ec = read_color(reader, True)
            start_lines.append({"width_twips": start_width, "color": sc, "style": "solid"})
            end_lines.append({"width_twips": end_width, "color": ec, "style": "solid"})
            continue
        flags = reader.read(16)
        start_cap = (flags >> 14) & 0x03
        join = (flags >> 12) & 0x03
        has_fill = bool(flags & (1 << 11))
        no_hscale = bool(flags & (1 << 10))
        no_vscale = bool(flags & (1 << 9))
        pixel_hinting = bool(flags & (1 << 8))
        no_close = bool(flags & (1 << 2))
        end_cap = flags & 0x03
        common = {
            "style": "line-style-2", "start_cap": start_cap, "join": join, "end_cap": end_cap,
            "no_horizontal_scale": no_hscale, "no_vertical_scale": no_vscale,
            "pixel_hinting": pixel_hinting, "no_close": no_close,
        }
        sl: dict[str, Any] = {"width_twips": start_width, **common}
        el: dict[str, Any] = {"width_twips": end_width, **common}
        if join == 2:
            miter = read_ui16(reader) / 256.0
            sl["miter_limit"] = miter
            el["miter_limit"] = miter
        if has_fill:
            sf, ef = read_morph_fill_single(reader)
            sl["fill"] = sf
            el["fill"] = ef
        else:
            sl["color"] = read_color(reader, True)
            el["color"] = read_color(reader, True)
        start_lines.append(sl)
        end_lines.append(el)
    return start_lines, end_lines


def _decode_edge_records(
    reader: BitReader,
    payload_len: int,
    version: int,
    fills: list[dict[str, Any]],
    lines: list[dict[str, Any]],
    max_edges: int,
    allow_morph_end_fallback: bool = False,
) -> tuple[list[dict[str, Any]], list[dict[str, Any]], int]:
    fill_bits = reader.read(4)
    line_bits = reader.read(4)
    current = (0, 0)
    fill0 = 0
    fill1 = 0
    line_style = 0
    fill_edges: dict[int, list[dict[str, Any]]] = defaultdict(list)
    line_edges: dict[int, list[dict[str, Any]]] = defaultdict(list)
    edge_count = 0
    terminated = False

    while reader.bit < payload_len * 8:
        type_flag = reader.read(1)
        if type_flag:
            straight = reader.read(1)
            n = reader.read(4) + 2
            control = None
            if straight:
                general = reader.read(1)
                if general:
                    dx, dy = reader.signed(n), reader.signed(n)
                else:
                    vertical = reader.read(1)
                    if vertical:
                        dx, dy = 0, reader.signed(n)
                    else:
                        dx, dy = reader.signed(n), 0
                end = (current[0] + dx, current[1] + dy)
            else:
                cdx, cdy = reader.signed(n), reader.signed(n)
                adx, ady = reader.signed(n), reader.signed(n)
                control = (current[0] + cdx, current[1] + cdy)
                end = (control[0] + adx, control[1] + ady)

            active_fill1 = fill1
            active_fill0 = fill0
            active_line = line_style
            if allow_morph_end_fallback and active_fill1 == 0 and active_fill0 == 0 and active_line == 0:
                if fills:
                    active_fill1 = 1
                elif lines:
                    active_line = 1
            if active_fill1:
                fill_edges[active_fill1].append({"start": current, "control": control, "end": end})
            if active_fill0:
                fill_edges[active_fill0].append({"start": end, "control": control, "end": current})
            if active_line:
                line_edges[active_line].append({"start": current, "control": control, "end": end})
            current = end
            edge_count += 1
            if edge_count > min(MAX_EDGES_PER_SHAPE, max_edges):
                raise ShapeError("shape edge count exceeds safety limit")
            continue

        flags = reader.read(5)
        if flags == 0:
            terminated = True
            break
        if flags & 0x01:
            move_bits = reader.read(5)
            current = (reader.signed(move_bits), reader.signed(move_bits))
        if flags & 0x02:
            fill0 = reader.read(fill_bits)
        if flags & 0x04:
            fill1 = reader.read(fill_bits)
        if flags & 0x08:
            line_style = reader.read(line_bits)
        if flags & 0x10 and not allow_morph_end_fallback:
            reader.align()
            fills.extend(read_fill_array(reader, version))
            lines.extend(read_line_array(reader, version))
            fill_bits = reader.read(4)
            line_bits = reader.read(4)

        if len(fills) > 65535 or len(lines) > 65535:
            raise ShapeError("shape style table exceeds safety limit")

    if not terminated:
        raise ShapeError("shape edge stream has no EndShapeRecord")

    invalid_fill_indices = sorted(i for i in fill_edges if i > len(fills))
    if invalid_fill_indices:
        raise ShapeError(
            "shape references undefined fill style index "
            + ", ".join(str(index) for index in invalid_fill_indices)
        )
    invalid_line_indices = sorted(i for i in line_edges if i > len(lines))
    if invalid_line_indices:
        raise ShapeError(
            "shape references undefined line style index "
            + ", ".join(str(index) for index in invalid_line_indices)
        )

    fill_records = [
        {"style_index": idx, "paint": fills[idx - 1], "contours": stitch_edges(fill_edges[idx])}
        for idx in sorted(fill_edges)
    ]
    line_records = [
        {"style_index": idx, "paint": lines[idx - 1], "contours": stitch_edges(line_edges[idx])}
        for idx in sorted(line_edges)
    ]
    return fill_records, line_records, edge_count


def parse_shape(payload: bytes, tag_code: int,
                max_edges: int = MAX_EDGES_PER_SHAPE) -> dict[str, Any]:
    version = SHAPE_TAGS[tag_code]
    if len(payload) < 4:
        raise ShapeError("truncated DefineShape payload")
    character_id = struct.unpack_from("<H", payload, 0)[0]
    reader = BitReader(payload, 2)
    bounds = read_rect(reader)
    edge_bounds = None
    shape_flags = 0
    if version == 4:
        edge_bounds = read_rect(reader)
        shape_flags = read_ui8(reader)

    fills = read_fill_array(reader, version)
    lines = read_line_array(reader, version)
    fill_records, line_records, edge_count = _decode_edge_records(
        reader, len(payload), version, fills, lines, max_edges
    )
    return {
        "character_id": character_id,
        "tag_code": tag_code,
        "shape_version": version,
        "bounds_twips": bounds,
        "edge_bounds_twips": edge_bounds,
        "shape4_flags": shape_flags,
        "fill_style_count": len(fills),
        "line_style_count": len(lines),
        "edge_count": edge_count,
        "fills": fill_records,
        "lines": line_records,
    }


def parse_morph_shape(payload: bytes, tag_code: int,
                      max_edges: int = MAX_EDGES_PER_SHAPE) -> dict[str, Any]:
    if len(payload) < 10:
        raise ShapeError("truncated DefineMorphShape payload")
    character_id = struct.unpack_from("<H", payload, 0)[0]
    reader = BitReader(payload, 2)
    start_bounds = read_rect(reader)
    end_bounds = read_rect(reader)
    start_edge_bounds = None
    end_edge_bounds = None
    shape_flags = 0
    if tag_code == 84:
        start_edge_bounds = read_rect(reader)
        end_edge_bounds = read_rect(reader)
        shape_flags = read_ui8(reader)
    offset_pos = reader.offset
    if offset_pos + 4 > len(payload):
        raise ShapeError("truncated DefineMorphShape end-edge offset")
    end_rel_offset = struct.unpack_from("<I", payload, offset_pos)[0]
    end_edges_abs = offset_pos + 4 + end_rel_offset
    if end_edges_abs > len(payload):
        raise ShapeError("DefineMorphShape end-edge offset exceeds payload")
    reader.bit = (offset_pos + 4) * 8

    start_fills, end_fills = read_morph_fill_array(reader)
    start_lines, end_lines = read_morph_line_array(reader, tag_code)

    start_fill_records, start_line_records, start_edge_count = _decode_edge_records(
        reader, len(payload), 4 if tag_code == 84 else 3, start_fills, start_lines, max_edges
    )
    remaining_edges = max(0, max_edges - start_edge_count)
    end_reader = BitReader(payload, end_edges_abs)
    end_fill_records, end_line_records, end_edge_count = _decode_edge_records(
        end_reader, len(payload), 4 if tag_code == 84 else 3,
        end_fills, end_lines, remaining_edges, allow_morph_end_fallback=True
    )
    return {
        "character_id": character_id,
        "tag_code": tag_code,
        "shape_version": 2 if tag_code == 84 else 1,
        "is_morph": True,
        "bounds_twips": start_bounds,
        "end_bounds_twips": end_bounds,
        "edge_bounds_twips": start_edge_bounds,
        "end_edge_bounds_twips": end_edge_bounds,
        "shape4_flags": shape_flags,
        "fill_style_count": len(start_fills),
        "line_style_count": len(start_lines),
        "edge_count": start_edge_count + end_edge_count,
        "fills": start_fill_records,
        "lines": start_line_records,
        "end_fills": end_fill_records,
        "end_lines": end_line_records,
    }


def extract_shapes(raw: bytes, source_name: str = "input.swf") -> dict[str, Any]:
    body, compression, version = _swf_body(raw)
    rect = _rect_bytes(body)
    if len(body) < rect + 4:
        raise ShapeError("truncated SWF frame header")
    records = []
    total_edges = 0
    failures = []
    seen_character_ids: set[int] = set()
    for code, payload, depth in _tags(body, rect + 4):
        if code not in SHAPE_TAGS and code not in MORPH_SHAPE_TAGS:
            continue
        if len(records) + len(failures) >= MAX_SHAPES:
            raise ShapeError("SWF shape count exceeds safety limit")
        character_id = struct.unpack_from("<H", payload, 0)[0] if len(payload) >= 2 else None
        if character_id is not None:
            if character_id in seen_character_ids:
                raise ShapeError(f"duplicate SWF shape character ID {character_id}")
            seen_character_ids.add(character_id)
        try:
            remaining_edges = MAX_TOTAL_EDGES - total_edges
            shape = (
                parse_morph_shape(payload, code, remaining_edges)
                if code in MORPH_SHAPE_TAGS
                else parse_shape(payload, code, remaining_edges)
            )
            total_edges += shape["edge_count"]
            if total_edges > MAX_TOTAL_EDGES:
                raise ShapeError("SWF total shape edge count exceeds safety limit")
            shape["tag_depth"] = depth
            records.append(shape)
        except (ShapeError, IndexError, struct.error) as exc:
            failures.append({
                "character_id": struct.unpack_from("<H", payload, 0)[0] if len(payload) >= 2 else None,
                "tag_code": code,
                "tag_depth": depth,
                "reason": str(exc)[:300],
            })
    result = {
        "schema_version": 1,
        "source": source_name,
        "source_sha256": hashlib.sha256(raw).hexdigest(),
        "swf_version": version,
        "compression": compression,
        "shape_count": len(records),
        "edge_count": total_edges,
        "unsupported_count": len(failures),
        "shapes": records,
        "unsupported": failures,
    }
    encoded = json.dumps(result, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    if len(encoded) > MAX_OUTPUT_BYTES:
        raise ShapeError("shape manifest exceeds output size limit")
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("swf", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    output = args.output.absolute()
    try:
        if output.resolve() == args.swf.resolve():
            raise ShapeError("SWF input and shape manifest output must be different files")
        result = extract_shapes(_read_swf_file(args.swf), args.swf.name)
        _atomic_write_text(output, json.dumps(result, indent=2, ensure_ascii=False) + "\n")
    except (OSError, ShapeError, ValueError) as exc:
        parser.error(str(exc))
    print(f"Extracted {result['shape_count']} vector shapes and {result['edge_count']} edges")
    print(f"Unsupported shapes: {result['unsupported_count']}")
    print(f"Shape manifest: {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
