#!/usr/bin/env python3
"""Extract non-executable SWF sprite timelines and placement events."""
from __future__ import annotations

import argparse
import hashlib
import json
import struct
from pathlib import Path
from typing import Any

from swf_extract_bitmaps import (MAX_DEPTH, MAX_TAGS, MAX_TAG_BYTES, _atomic_write_text,
                                 _read_swf_file, _rect_bytes, _swf_body)

MAX_OUTPUT_BYTES = 96 * 1024 * 1024
MAX_TIMELINE_EVENTS = 250_000
MAX_TIMELINE_FRAMES = 100_000
MAX_TIMELINE_SPRITES = 50_000


class TimelineError(ValueError):
    pass


class BitReader:
    def __init__(self, data: bytes, offset: int = 0):
        self.data = data
        self.bit = offset * 8

    def read(self, count: int) -> int:
        if count < 0 or self.bit + count > len(self.data) * 8:
            raise TimelineError("truncated SWF bit field")
        value = 0
        for _ in range(count):
            byte = self.data[self.bit >> 3]
            shift = 7 - (self.bit & 7)
            value = (value << 1) | ((byte >> shift) & 1)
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


def _matrix(data: bytes, offset: int) -> tuple[dict[str, Any], int]:
    bits = BitReader(data, offset)
    scale_x = scale_y = 1.0
    rotate_skew_0 = rotate_skew_1 = 0.0
    if bits.read(1):
        n = bits.read(5)
        scale_x = bits.signed(n) / 65536.0
        scale_y = bits.signed(n) / 65536.0
    if bits.read(1):
        n = bits.read(5)
        rotate_skew_0 = bits.signed(n) / 65536.0
        rotate_skew_1 = bits.signed(n) / 65536.0
    n = bits.read(5)
    translate_x = bits.signed(n) if n else 0
    translate_y = bits.signed(n) if n else 0
    return ({
        "scale_x": scale_x, "scale_y": scale_y,
        "rotate_skew_0": rotate_skew_0, "rotate_skew_1": rotate_skew_1,
        "translate_x_twips": translate_x, "translate_y_twips": translate_y,
    }, bits.offset)


def _cxform_alpha(data: bytes, offset: int) -> tuple[dict[str, Any], int]:
    bits = BitReader(data, offset)
    has_add, has_mult = bits.read(1), bits.read(1)
    n = bits.read(4)
    mult = [256, 256, 256, 256]
    add = [0, 0, 0, 0]
    if has_mult:
        mult = [bits.signed(n) for _ in range(4)]
    if has_add:
        add = [bits.signed(n) for _ in range(4)]
    return {"multiply": mult, "add": add}, bits.offset


def _cstring(data: bytes, offset: int, limit: int) -> tuple[str, int]:
    end = data.find(b"\x00", offset, limit)
    if end < 0:
        raise TimelineError("unterminated SWF string")
    return data[offset:end].decode("utf-8", errors="replace"), end + 1


def _tag_header(data: bytes, offset: int, end: int) -> tuple[int, int, int]:
    if end - offset < 2:
        raise TimelineError("truncated SWF tag header")
    header = struct.unpack_from("<H", data, offset)[0]
    offset += 2
    code, length = header >> 6, header & 0x3F
    if length == 0x3F:
        if end - offset < 4:
            raise TimelineError("truncated SWF long tag header")
        length = struct.unpack_from("<I", data, offset)[0]
        offset += 4
    if length > MAX_TAG_BYTES:
        raise TimelineError("SWF tag length exceeds safety limit")
    payload_end = offset + length
    if payload_end > end:
        raise TimelineError("SWF tag exceeds its containing stream")
    return code, offset, payload_end


def _parse_place_object(data: bytes, start: int, end: int) -> dict[str, Any]:
    if end - start < 4:
        raise TimelineError("truncated PlaceObject tag")
    character_id, depth = struct.unpack_from("<HH", data, start)
    matrix, offset = _matrix(data, start + 4)
    if offset > end:
        raise TimelineError("PlaceObject matrix exceeds tag")
    return {"type": "place", "depth": depth, "character_id": character_id,
            "matrix": matrix, "place_object_version": 1}


def _parse_remove_object(data: bytes, start: int, end: int) -> dict[str, Any]:
    if end - start != 4:
        raise TimelineError("invalid RemoveObject tag length")
    character_id, depth = struct.unpack_from("<HH", data, start)
    return {"type": "remove", "depth": depth, "character_id": character_id,
            "remove_object_version": 1}


def _parse_place_object2(data: bytes, start: int, end: int) -> dict[str, Any]:
    if end - start < 3:
        raise TimelineError("truncated PlaceObject2 tag")
    flags = data[start]
    depth = struct.unpack_from("<H", data, start + 1)[0]
    offset = start + 3
    event: dict[str, Any] = {"type": "place", "depth": depth, "flags": flags}
    if flags & 0x02:
        if offset + 2 > end:
            raise TimelineError("truncated PlaceObject2 character ID")
        event["character_id"] = struct.unpack_from("<H", data, offset)[0]
        offset += 2
    if flags & 0x04:
        event["matrix"], offset = _matrix(data, offset)
        if offset > end:
            raise TimelineError("PlaceObject2 matrix exceeds tag")
    if flags & 0x08:
        event["color_transform"], offset = _cxform_alpha(data, offset)
        if offset > end:
            raise TimelineError("PlaceObject2 color transform exceeds tag")
    if flags & 0x10:
        if offset + 2 > end:
            raise TimelineError("truncated PlaceObject2 ratio")
        event["ratio"] = struct.unpack_from("<H", data, offset)[0]
        offset += 2
    if flags & 0x20:
        event["name"], offset = _cstring(data, offset, end)
    if flags & 0x40:
        if offset + 2 > end:
            raise TimelineError("truncated PlaceObject2 clip depth")
        event["clip_depth"] = struct.unpack_from("<H", data, offset)[0]
        offset += 2
    if flags & 0x80:
        event["clip_actions_omitted"] = True
    if offset > end:
        raise TimelineError("PlaceObject2 fields exceed tag payload")
    return event


def _parse_filter_list(data: bytes, offset: int, end: int) -> tuple[list[dict[str, Any]], int]:
    if offset >= end:
        raise TimelineError("truncated SWF filter list header")
    count = data[offset]
    offset += 1
    filters: list[dict[str, Any]] = []
    for _ in range(count):
        if offset >= end:
            raise TimelineError("truncated SWF filter entry")
        fid = data[offset]
        offset += 1
        if fid == 0:  # DropShadow
            if offset + 23 > end:
                raise TimelineError("truncated DropShadowFilter")
            r, g, b, a = data[offset], data[offset + 1], data[offset + 2], data[offset + 3]
            filters.append({"id": fid, "type": "drop_shadow", "color": [r, g, b, a]})
            offset += 23
        elif fid == 1:  # Blur
            if offset + 9 > end:
                raise TimelineError("truncated BlurFilter")
            filters.append({"id": fid, "type": "blur"})
            offset += 9
        elif fid == 2:  # Glow
            if offset + 15 > end:
                raise TimelineError("truncated GlowFilter")
            r, g, b, a = data[offset], data[offset + 1], data[offset + 2], data[offset + 3]
            filters.append({"id": fid, "type": "glow", "color": [r, g, b, a]})
            offset += 15
        elif fid == 3:  # Bevel
            if offset + 27 > end:
                raise TimelineError("truncated BevelFilter")
            filters.append({"id": fid, "type": "bevel"})
            offset += 27
        elif fid in (4, 7):  # GradientGlow / GradientBevel
            if offset >= end:
                raise TimelineError("truncated GradientFilter count")
            n = data[offset]
            offset += 1
            size = 5 * n + 19
            if offset + size > end:
                raise TimelineError("truncated GradientFilter body")
            filters.append({"id": fid, "type": "gradient_glow" if fid == 4 else "gradient_bevel", "stops": n})
            offset += size
        elif fid == 5:  # Convolution
            if offset + 10 > end:
                raise TimelineError("truncated ConvolutionFilter header")
            mx, my = data[offset], data[offset + 1]
            size = 10 + 4 * mx * my + 5
            if offset + size > end:
                raise TimelineError("truncated ConvolutionFilter matrix")
            filters.append({"id": fid, "type": "convolution", "width": mx, "height": my})
            offset += size
        elif fid == 6:  # ColorMatrix
            if offset + 80 > end:
                raise TimelineError("truncated ColorMatrixFilter")
            matrix = list(struct.unpack_from("<20f", data, offset))
            filters.append({"id": fid, "type": "color_matrix", "matrix": [round(v, 4) for v in matrix]})
            offset += 80
        else:
            raise TimelineError(f"unknown SWF filter ID {fid}")
    return filters, offset


def _parse_place_object3(data: bytes, start: int, end: int) -> dict[str, Any]:
    if end - start < 4:
        raise TimelineError("truncated PlaceObject3 tag")
    flags = data[start]
    flags2 = data[start + 1]
    depth = struct.unpack_from("<H", data, start + 2)[0]
    offset = start + 4
    event: dict[str, Any] = {
        "type": "place", "depth": depth, "flags": flags, "flags2": flags2,
        "place_object_version": 3,
    }
    has_character = bool(flags & 0x02)
    if (flags2 & 0x08) or ((flags2 & 0x10) and has_character):
        event["class_name"], offset = _cstring(data, offset, end)
    if has_character:
        if offset + 2 > end:
            raise TimelineError("truncated PlaceObject3 character ID")
        event["character_id"] = struct.unpack_from("<H", data, offset)[0]
        offset += 2
    if flags & 0x04:
        event["matrix"], offset = _matrix(data, offset)
    if flags & 0x08:
        event["color_transform"], offset = _cxform_alpha(data, offset)
    if flags & 0x10:
        if offset + 2 > end:
            raise TimelineError("truncated PlaceObject3 ratio")
        event["ratio"] = struct.unpack_from("<H", data, offset)[0]
        offset += 2
    if flags & 0x20:
        event["name"], offset = _cstring(data, offset, end)
    if flags & 0x40:
        if offset + 2 > end:
            raise TimelineError("truncated PlaceObject3 clip depth")
        event["clip_depth"] = struct.unpack_from("<H", data, offset)[0]
        offset += 2
    if flags2 & 0x01:
        filter_start = offset
        try:
            event["filters"], offset = _parse_filter_list(data, offset, end)
        except TimelineError:
            event["filter_list_omitted"] = True
            event["remaining_optional_data_bytes"] = end - filter_start
            return event
    if flags2 & 0x02:
        if offset >= end:
            raise TimelineError("truncated PlaceObject3 blend mode")
        event["blend_mode"] = data[offset]
        offset += 1
    if flags2 & 0x04:
        if offset >= end:
            raise TimelineError("truncated PlaceObject3 bitmap cache flag")
        event["bitmap_cache"] = data[offset]
        offset += 1
    if flags2 & 0x20:
        if offset >= end:
            raise TimelineError("truncated PlaceObject3 visibility flag")
        event["visible"] = data[offset] != 0
        offset += 1
    if flags2 & 0x40:
        if offset + 4 > end:
            raise TimelineError("truncated PlaceObject3 opaque background")
        event["opaque_background_rgba"] = list(data[offset:offset + 4])
        offset += 4
    if flags & 0x80:
        event["clip_actions_omitted"] = True
        event["remaining_optional_data_bytes"] = end - offset
        return event
    if offset > end:
        raise TimelineError("PlaceObject3 fields exceed tag payload")
    return event


def _parse_stream(data: bytes, start: int, end: int, sprite_id: int | None,
                  depth: int, sprites: list[dict[str, Any]], counter: list[int]) -> dict[str, Any]:
    if depth > MAX_DEPTH:
        raise TimelineError("nested sprite depth limit exceeded")
    frames: list[dict[str, Any]] = []
    events: list[dict[str, Any]] = []
    pending_label: str | None = None
    offset = start
    terminated = False

    def add_event(event: dict[str, Any]) -> None:
        counter[1] += 1
        if counter[1] > MAX_TIMELINE_EVENTS:
            raise TimelineError("SWF timeline event count exceeds safety limit")
        events.append(event)

    while offset < end:
        code, payload_start, payload_end = _tag_header(data, offset, end)
        counter[0] += 1
        if counter[0] > MAX_TAGS:
            raise TimelineError("SWF tag count limit exceeded")
        if code == 39:
            counter[3] += 1
            if counter[3] > MAX_TIMELINE_SPRITES:
                raise TimelineError("SWF nested sprite count exceeds safety limit")
            if payload_end - payload_start < 4:
                raise TimelineError("truncated DefineSprite header")
            child_id, declared_frames = struct.unpack_from("<HH", data, payload_start)
            timeline = _parse_stream(data, payload_start + 4, payload_end, child_id,
                                     depth + 1, sprites, counter)
            timeline["declared_frame_count"] = declared_frames
            timeline["frame_count_matches_declared"] = (
                timeline["frame_count"] == declared_frames
            )
            sprites.append(timeline)
        elif code == 4:
            add_event(_parse_place_object(data, payload_start, payload_end))
        elif code == 5:
            add_event(_parse_remove_object(data, payload_start, payload_end))
        elif code == 26:
            add_event(_parse_place_object2(data, payload_start, payload_end))
        elif code == 70:
            add_event(_parse_place_object3(data, payload_start, payload_end))
        elif code == 28:
            if payload_end - payload_start != 2:
                raise TimelineError("invalid RemoveObject2 tag length")
            layer = struct.unpack_from("<H", data, payload_start)[0]
            add_event({"type": "remove", "depth": layer})
        elif code == 43:
            pending_label, _ = _cstring(data, payload_start, payload_end)
        elif code == 1:
            counter[2] += 1
            if counter[2] > MAX_TIMELINE_FRAMES:
                raise TimelineError("SWF timeline frame count exceeds safety limit")
            frames.append({"index": len(frames) + 1, "label": pending_label,
                           "events": events})
            pending_label = None
            events = []
        elif code == 0:
            if payload_end != payload_start:
                raise TimelineError("SWF End tag must not contain a payload")
            if payload_end != end:
                raise TimelineError("SWF timeline stream contains bytes after its End tag")
            terminated = True
            break
        offset = payload_end
    if not terminated:
        raise TimelineError("SWF timeline stream is missing its End tag")
    result: dict[str, Any] = {
        "sprite_id": sprite_id,
        "frame_count": len(frames),
        "frames": frames,
    }
    if events or pending_label is not None:
        result["trailing_events"] = events
        if pending_label is not None:
            result["trailing_label"] = pending_label
    return result


def extract_timeline(raw: bytes, source_name: str = "input.swf") -> dict[str, Any]:
    body, compression, version = _swf_body(raw)
    rect = _rect_bytes(body)
    if len(body) < rect + 4:
        raise TimelineError("truncated SWF frame header")
    sprites: list[dict[str, Any]] = []
    frame_rate_raw, declared_frame_count = struct.unpack_from("<HH", body, rect)
    frame_rate = frame_rate_raw / 256.0
    root = _parse_stream(body, rect + 4, len(body), None, 0, sprites, [0, 0, 0, 0])
    sprite_ids: set[int] = set()
    for sprite in sprites:
        sprite_id = sprite["sprite_id"]
        if sprite_id in sprite_ids:
            raise TimelineError(f"duplicate SWF sprite character ID {sprite_id}")
        sprite_ids.add(sprite_id)
    root["declared_frame_count"] = declared_frame_count
    root["frame_count_matches_declared"] = (
        root["frame_count"] == declared_frame_count
    )
    result = {
        "schema_version": 1,
        "frame_rate": frame_rate,
        "declared_frame_count": declared_frame_count,
        "source": source_name,
        "source_sha256": hashlib.sha256(raw).hexdigest(),
        "swf_version": version,
        "compression": compression,
        "root_timeline": root,
        "sprites": sprites,
        "sprite_count": len(sprites),
    }
    encoded = json.dumps(result, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    if len(encoded) > MAX_OUTPUT_BYTES:
        raise TimelineError("timeline manifest exceeds output size limit")
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("swf", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    output = args.output.absolute()
    try:
        if output.resolve() == args.swf.resolve():
            raise TimelineError("SWF input and timeline manifest output must be different files")
        result = extract_timeline(_read_swf_file(args.swf), args.swf.name)
        _atomic_write_text(output, json.dumps(result, indent=2, ensure_ascii=False) + "\n")
    except (OSError, TimelineError, ValueError) as exc:
        parser.error(str(exc))
    print(f"Indexed {result['root_timeline']['frame_count']} root frames and {result['sprite_count']} sprites")
    print(f"Timeline manifest: {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
