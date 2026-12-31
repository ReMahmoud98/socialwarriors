#!/usr/bin/env python3
"""Inventory Social Wars source assets without executing SWF content."""

from __future__ import annotations

import argparse
import hashlib
import json
import struct
import zlib
from pathlib import Path
from typing import Any


MAX_HEADER_PROBE_BYTES = 64
MAX_DECLARED_SWF_BYTES = 256 * 1024 * 1024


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
        # ZWS has an LZMA-specific length/properties header. Leave its timeline
        # metadata unset until the dedicated LZMA asset decoder is implemented.
        return details
    if not body:
        return details
    nbits = body[0] >> 3
    rect_bytes = (5 + 4 * nbits * 2 + 7) // 8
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
    report = inventory(root, include_hashes=not args.no_hash)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"Indexed {report['file_count']} files from {root}")
    for kind, values in sorted(report["totals"].items()):
        print(f"{kind:12} {values['files']:5} files  {values['bytes']:12} bytes")
    print(f"Manifest: {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
