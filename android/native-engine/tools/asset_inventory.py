#!/usr/bin/env python3
"""Inventory Social Wars source assets without executing SWF content."""

from __future__ import annotations

import argparse
import hashlib
import json
import lzma
import struct
import zlib
from pathlib import Path
from typing import Any

from swf_extract_bitmaps import _atomic_write_text


MAX_HEADER_PROBE_BYTES = 64
MAX_DECLARED_SWF_BYTES = 256 * 1024 * 1024
MAX_COMPRESSED_SWF_BYTES = 128 * 1024 * 1024


def swf_header(path: Path) -> dict[str, Any]:
    with path.open("rb") as stream:
        raw = stream.read(64 * 1024)
    if len(raw) < 8:
        return {"valid_header": False}
    signature = raw[:3].decode("ascii", errors="replace")
    if signature not in {"FWS", "CWS", "ZWS"}:
        return {"valid_header": False}
    declared_length = struct.unpack("<I", raw[4:8])[0]
    if declared_length < 8 or declared_length > MAX_DECLARED_SWF_BYTES:
        return {"valid_header": True, "declared_uncompressed_bytes": declared_length,
                "header_probe_rejected": "declared-size-limit"}
    details: dict[str, Any] = {
        "valid_header": True,
        "compression": {"FWS": "none", "CWS": "zlib", "ZWS": "lzma"}[signature],
        "version": raw[3],
        "declared_uncompressed_bytes": declared_length,
    }
    if signature == "FWS":
        body = raw[8:8 + MAX_HEADER_PROBE_BYTES]
    elif signature == "CWS":
        try:
            body = zlib.decompressobj().decompress(raw[8:], MAX_HEADER_PROBE_BYTES)
        except zlib.error:
            return details
    else:
        if len(raw) < 17:
            details["header_probe_rejected"] = "truncated-zws-header"
            return details
        compressed_length = struct.unpack_from("<I", raw, 8)[0]
        if (compressed_length > MAX_COMPRESSED_SWF_BYTES
                or path.stat().st_size != 17 + compressed_length):
            details["header_probe_rejected"] = "invalid-zws-compressed-length"
            return details
        properties = raw[12]
        if properties >= 9 * 5 * 5:
            details["header_probe_rejected"] = "invalid-zws-lzma-properties"
            return details
        lc = properties % 9
        remainder = properties // 9
        lp = remainder % 5
        pb = remainder // 5
        dictionary_size = struct.unpack_from("<I", raw, 13)[0]
        if dictionary_size < 4096 or dictionary_size > MAX_DECLARED_SWF_BYTES:
            details["header_probe_rejected"] = "invalid-zws-dictionary-size"
            return details
        decoder = lzma.LZMADecompressor(
            format=lzma.FORMAT_RAW,
            filters=[{"id": lzma.FILTER_LZMA1, "dict_size": dictionary_size,
                      "lc": lc, "lp": lp, "pb": pb}],
        )
        try:
            body = decoder.decompress(raw[17:], max_length=MAX_HEADER_PROBE_BYTES)
        except lzma.LZMAError:
            details["header_probe_rejected"] = "invalid-zws-lzma-stream"
            return details
    if not body:
        return details
    nbits = body[0] >> 3
    rect_bytes = (5 + 4 * nbits + 7) // 8
    frame_offset = rect_bytes
    if len(body) >= frame_offset + 4:
        frame_rate_raw, frame_count = struct.unpack_from("<HH", body, frame_offset)
        details["frame_rate"] = round(frame_rate_raw / 256.0, 3)
        details["frame_count"] = frame_count
    return details

def digest(path: Path) -> str:
    value = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            value.update(chunk)
    return value.hexdigest()


def classify(path: Path) -> str:
    suffix = path.suffix.lower()
    return {
        ".swf": "swf",
        ".jpg": "image",
        ".jpeg": "image",
        ".png": "image",
        ".gif": "image",
        ".webp": "image",
        ".mp3": "audio",
        ".wav": "audio",
        ".ogg": "audio",
        ".mp4": "video",
        ".json": "game-data",
        ".xml": "metadata",
        ".ttf": "font",
        ".otf": "font",
    }.get(suffix, "other")


def validate_output_path(root: Path, output: Path) -> Path:
    root = root.resolve()
    output = output.absolute()
    resolved_output = output.resolve()
    if resolved_output == root or root in resolved_output.parents:
        raise ValueError("asset inventory output must be outside the source directory")
    return output


def inventory(root: Path, include_hashes: bool) -> dict[str, Any]:
    records: list[dict[str, Any]] = []
    totals: dict[str, dict[str, int]] = {}
    for path in sorted(p for p in root.rglob("*") if p.is_file() and not p.is_symlink()):
        relative = path.relative_to(root).as_posix()
        kind = classify(path)
        size = path.stat().st_size
        bucket = totals.setdefault(kind, {"files": 0, "bytes": 0})
        bucket["files"] += 1
        bucket["bytes"] += size
        record: dict[str, Any] = {"path": relative, "type": kind, "bytes": size}
        if path.suffix.lower() == ".swf":
            record["swf"] = swf_header(path)
        if include_hashes:
            record["sha256"] = digest(path)
        records.append(record)
    return {
        "schema_version": 1,
        "source_root": str(root),
        "file_count": len(records),
        "totals": totals,
        "assets": records,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True, help="Root directory containing assets")
    parser.add_argument("--output", type=Path, required=True, help="JSON manifest output path")
    parser.add_argument("--no-hash", action="store_true", help="Skip SHA-256 hashing for a faster first pass")
    args = parser.parse_args()
    root = args.source.resolve()
    if not root.is_dir():
        parser.error(f"asset source directory does not exist: {root}")
    try:
        output = validate_output_path(root, args.output)
        report = inventory(root, include_hashes=not args.no_hash)
        _atomic_write_text(output, json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    except (OSError, ValueError) as exc:
        parser.error(str(exc))
    print(f"Indexed {report['file_count']} files from {root}")
    for kind, values in sorted(report["totals"].items()):
        print(f"{kind:12} {values['files']:5} files  {values['bytes']:12} bytes")
    print(f"Manifest: {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
