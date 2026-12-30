#!/usr/bin/env python3
"""Inspect SWF structure and asset tag inventory without executing ActionScript."""

from __future__ import annotations

import argparse
import json
import lzma
import struct
import zlib
from collections import Counter
from pathlib import Path
from typing import Any

TAG_NAMES = {
    0: "End", 1: "ShowFrame", 2: "DefineShape", 6: "DefineBits",
    7: "DefineButton", 8: "JPEGTables", 9: "SetBackgroundColor",
    10: "DefineFont", 11: "DefineText", 12: "DoAction",
    13: "DefineFontInfo", 14: "DefineSound", 15: "StartSound",
    17: "DefineButtonSound", 18: "SoundStreamHead", 19: "SoundStreamBlock",
    20: "DefineBitsLossless", 21: "DefineBitsJPEG2", 22: "DefineShape2",
    23: "DefineButtonCxform", 24: "Protect", 26: "PlaceObject2",
    28: "RemoveObject2", 32: "DefineShape3", 33: "DefineText2",
    34: "DefineButton2", 35: "DefineBitsJPEG3", 36: "DefineBitsLossless2",
    37: "DefineEditText", 39: "DefineSprite", 43: "FrameLabel",
    45: "SoundStreamHead2", 46: "DefineMorphShape", 48: "DefineFont2",
    56: "ExportAssets", 57: "ImportAssets", 58: "EnableDebugger",
    59: "DoInitAction", 60: "DefineVideoStream", 61: "VideoFrame",
    62: "DefineFontInfo2", 64: "EnableDebugger2", 65: "ScriptLimits",
    66: "SetTabIndex", 69: "FileAttributes", 70: "PlaceObject3",
    71: "ImportAssets2", 73: "DefineFontAlignZones", 74: "CSMTextSettings",
    75: "DefineFont3", 76: "SymbolClass", 77: "Metadata",
    78: "DefineScalingGrid",
    82: "DoABC", 83: "DefineShape4", 84: "DefineMorphShape2",
    86: "DefineSceneAndFrameLabelData", 87: "DefineBinaryData",
    88: "DefineFontName", 90: "DefineBitsJPEG4", 91: "EnableTelemetry",
}
BITMAP_TAGS = {6, 20, 21, 35, 36, 90}
SHAPE_TAGS = {2, 22, 32, 83}
FONT_TAGS = {10, 48, 62, 75, 88}
SOUND_TAGS = {14, 15, 18, 19, 45}
SCRIPT_TAGS = {12, 59, 82}


class SwfError(ValueError):
    pass


MAX_INPUT_BYTES = 128 * 1024 * 1024
MAX_DECODED_BYTES = 256 * 1024 * 1024


def _decompress(data: bytes) -> tuple[bytes, str, int]:
    if len(data) > MAX_INPUT_BYTES:
        raise SwfError("SWF input exceeds safety limit")
    if len(data) < 8:
        raise SwfError("file is shorter than the SWF header")
    signature = data[:3]
    version = data[3]
    declared = struct.unpack_from("<I", data, 4)[0]
    if declared < 8 or declared > MAX_DECODED_BYTES:
        raise SwfError("declared SWF size exceeds safety limit")
    expected = declared - 8
    if signature == b"FWS":
        body, compression = data[8:], "none"
    elif signature == b"CWS":
        try:
            dec = zlib.decompressobj()
            body = dec.decompress(data[8:], expected + 1)
        except zlib.error as exc:
            raise SwfError(f"invalid CWS zlib stream: {exc}") from exc
        if (len(body) != expected or not dec.eof or dec.unconsumed_tail
                or dec.unused_data):
            raise SwfError("CWS decompressed size or stream termination is invalid")
        compression = "zlib"
    elif signature == b"ZWS":
        if len(data) < 17:
            raise SwfError("truncated ZWS LZMA header")
        compressed_length = struct.unpack_from("<I", data, 8)[0]
        if compressed_length > MAX_INPUT_BYTES or len(data) != 17 + compressed_length:
            raise SwfError("ZWS compressed length is invalid")
        props = data[12:17]
        prop = props[0]
        if prop >= 9 * 5 * 5:
            raise SwfError("invalid ZWS LZMA properties")
        lc = prop % 9
        remainder = prop // 9
        lp = remainder % 5
        pb = remainder // 5
        dictionary_size = struct.unpack_from("<I", props, 1)[0]
        if dictionary_size < 4096 or dictionary_size > MAX_DECODED_BYTES:
            raise SwfError("ZWS LZMA dictionary exceeds safety limit")
        try:
            dec = lzma.LZMADecompressor(
                format=lzma.FORMAT_RAW,
                filters=[{
                    "id": lzma.FILTER_LZMA1,
                    "dict_size": dictionary_size,
                    "lc": lc,
                    "lp": lp,
                    "pb": pb,
                }],
            )
            body = dec.decompress(data[17:], max_length=expected + 1)
        except lzma.LZMAError as exc:
            raise SwfError(f"invalid ZWS LZMA stream: {exc}") from exc
        if len(body) != expected or not dec.eof or dec.unused_data:
            raise SwfError("ZWS decompressed size or stream termination is invalid")
        compression = "lzma"
    else:
        raise SwfError("unknown SWF signature")
    if len(body) != expected:
        raise SwfError(
            f"declared uncompressed size {declared} does not match decoded size {len(body) + 8}"
        )
    return body, compression, version


def _rect_size(data: bytes, offset: int) -> int:
    if offset >= len(data):
        raise SwfError("missing SWF frame RECT")
    nbits = data[offset] >> 3
    bit_count = 5 + nbits * 4
    size = (bit_count + 7) // 8
    if offset + size > len(data):
        raise SwfError("truncated SWF frame RECT")
    return size


def _tag_stream(data: bytes, offset: int, end: int, depth: int,
                records: list[dict[str, Any]], counts: Counter[int],
                max_depth: int) -> None:
    if depth > max_depth:
        raise SwfError("nested DefineSprite depth limit exceeded")
    while offset < end:
        if end - offset < 2:
            raise SwfError("truncated SWF tag header")
        header = struct.unpack_from("<H", data, offset)[0]
        offset += 2
        code, length = header >> 6, header & 0x3F
        if length == 0x3F:
            if end - offset < 4:
                raise SwfError("truncated long SWF tag length")
            length = struct.unpack_from("<I", data, offset)[0]
            offset += 4
        payload_start = offset
        payload_end = payload_start + length
        if payload_end > end:
            raise SwfError(f"tag {code} extends beyond its containing stream")
        counts[code] += 1
        record: dict[str, Any] = {
            "code": code,
            "name": TAG_NAMES.get(code, f"Tag{code}"),
            "length": length,
            "depth": depth,
        }
        if code == 39 and length >= 4:
            sprite_id, frame_count = struct.unpack_from("<HH", data, payload_start)
            record.update({"sprite_id": sprite_id, "sprite_frame_count": frame_count})
        elif code in BITMAP_TAGS and length >= 2:
            record["character_id"] = struct.unpack_from("<H", data, payload_start)[0]
        elif code in SHAPE_TAGS | FONT_TAGS | SOUND_TAGS and length >= 2:
            record["character_id"] = struct.unpack_from("<H", data, payload_start)[0]
        records.append(record)
        if code == 39:
            if length < 4:
                raise SwfError("DefineSprite tag is shorter than its fixed header")
            _tag_stream(data, payload_start + 4, payload_end, depth + 1,
                        records, counts, max_depth)
        offset = payload_end
        if code == 0:
            return


def inspect_bytes(data: bytes, max_depth: int = 32) -> dict[str, Any]:
    body, compression, version = _decompress(data)
    rect_length = _rect_size(body, 0)
    frame_header = rect_length
    if len(body) < frame_header + 4:
        raise SwfError("truncated SWF frame header")
    frame_rate_raw, frame_count = struct.unpack_from("<HH", body, frame_header)
    tag_offset = frame_header + 4
    records: list[dict[str, Any]] = []
    counts: Counter[int] = Counter()
    _tag_stream(body, tag_offset, len(body), 0, records, counts, max_depth)
    total_frames = sum(1 for item in records if item["code"] == 1 and item["depth"] == 0)
    return {
        "valid": True,
        "version": version,
        "compression": compression,
        "uncompressed_bytes": len(body) + 8,
        "frame_rate": round(frame_rate_raw / 256.0, 3),
        "declared_frame_count": frame_count,
        "top_level_show_frames": total_frames,
        "tag_count": len(records),
        "tag_counts": {
            TAG_NAMES.get(code, f"Tag{code}"): count
            for code, count in sorted(counts.items())
        },
        "asset_counts": {
            "bitmaps": sum(counts[code] for code in BITMAP_TAGS),
            "shapes": sum(counts[code] for code in SHAPE_TAGS),
            "fonts": sum(counts[code] for code in FONT_TAGS),
            "sounds": sum(counts[code] for code in SOUND_TAGS),
            "scripts_not_executed": sum(counts[code] for code in SCRIPT_TAGS),
            "sprites": counts[39],
        },
        "tags": records,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("swf", type=Path)
    parser.add_argument("--summary-only", action="store_true")
    parser.add_argument("--max-depth", type=int, default=32)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.max_depth < 0:
        parser.error("--max-depth must be non-negative")
    try:
        result = inspect_bytes(args.swf.read_bytes(), max_depth=args.max_depth)
    except (OSError, SwfError) as exc:
        parser.error(str(exc))
    if args.summary_only:
        result.pop("tags", None)
    encoded = json.dumps(result, indent=2, ensure_ascii=False) + "\n"
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(encoded, encoding="utf-8")
    else:
        print(encoded, end="")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
