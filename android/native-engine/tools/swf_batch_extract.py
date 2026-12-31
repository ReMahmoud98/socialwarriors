#!/usr/bin/env python3
"""Batch-extract SWF bitmaps and timelines into collision-free source namespaces.

The tool never executes ActionScript. Each source SWF gets its own directory because
character IDs are only unique within a SWF file. Extraction is bounded by file count,
input size, and aggregate committed output size; failed or oversized sources are discarded.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import tempfile
from pathlib import Path, PurePosixPath
from typing import Any

from swf_extract_bitmaps import (MAX_OUTPUT_BYTES as MAX_BITMAP_OUTPUT_BYTES,
                                 ExtractError, _read_swf_file, extract_bytes)
from swf_extract_shapes import ShapeError, extract_shapes
from swf_timeline import TimelineError, extract_timeline

MAX_SOURCE_BYTES = 128 * 1024 * 1024
MAX_TOTAL_OUTPUT_BYTES = 512 * 1024 * 1024


def source_key(relative: str) -> str:
    stem = re.sub(r"[^a-zA-Z0-9_-]+", "_", Path(relative).with_suffix("").as_posix()).strip("_")
    digest = hashlib.sha256(relative.encode("utf-8")).hexdigest()[:10]
    return f"{stem[:72] or 'asset'}_{digest}"


def directory_size(root: Path) -> int:
    return sum(p.stat().st_size for p in root.rglob("*") if p.is_file())


def _publish_directory(staging: Path, destination: Path) -> None:
    if destination.is_symlink() or (destination.exists() and not destination.is_dir()):
        raise ValueError("SWF namespace destination must be a real directory")
    backup = None
    if destination.exists():
        backup = Path(tempfile.mkdtemp(prefix=f".{destination.name}.backup-", dir=destination.parent))
        backup.rmdir()
        os.replace(destination, backup)
    try:
        os.replace(staging, destination)
    except Exception:
        if backup is not None:
            os.replace(backup, destination)
        raise
    if backup is not None:
        shutil.rmtree(backup, ignore_errors=True)


def _atomic_write(path: Path, content: str) -> None:
    fd, temporary = tempfile.mkstemp(prefix=f".{path.name}.staging-", dir=path.parent)
    temp_path = Path(temporary)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as stream:
            stream.write(content)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temp_path, path)
    finally:
        if temp_path.exists():
            temp_path.unlink()


def resolve_candidates(source_root: Path, include_list: Path | None) -> list[Path]:
    if include_list is None:
        return sorted(p for p in source_root.rglob("*.swf")
                      if p.is_file() and not p.is_symlink())

    candidates: list[Path] = []
    seen: set[str] = set()
    for line_number, raw_line in enumerate(include_list.read_text(encoding="utf-8").splitlines(), 1):
        relative = raw_line.strip()
        if not relative or relative.startswith("#"):
            continue
        logical = PurePosixPath(relative)
        if (logical.is_absolute() or "\\" in relative or
                any(part in ("", ".", "..") for part in logical.parts) or
                logical.suffix.lower() != ".swf"):
            raise ValueError(f"invalid SWF include path at line {line_number}: {relative}")
        normalized = logical.as_posix()
        if normalized in seen:
            continue
        candidate = source_root.joinpath(*logical.parts)
        if candidate.is_symlink() or not candidate.is_file():
            raise ValueError(f"listed SWF is missing or is a symlink: {relative}")
        resolved = candidate.resolve()
        if source_root not in resolved.parents:
            raise ValueError(f"listed SWF escapes source root: {relative}")
        seen.add(normalized)
        candidates.append(resolved)
    return candidates


def _validate_character_ids(bitmap_manifest: dict[str, Any],
                            timeline: dict[str, Any],
                            shapes: dict[str, Any]) -> None:
    seen: dict[int, str] = {}

    def add(character_id: Any, kind: str) -> None:
        if not isinstance(character_id, int):
            return
        previous = seen.get(character_id)
        if previous is not None:
            raise ExtractError(
                f"duplicate SWF character ID {character_id} across {previous} and {kind}"
            )
        seen[character_id] = kind

    for item in bitmap_manifest.get("bitmaps", []):
        add(item.get("character_id"), "bitmap")
    for item in shapes.get("shapes", []):
        add(item.get("character_id"), "shape")
    for item in shapes.get("unsupported", []):
        add(item.get("character_id"), "unsupported shape")
    for item in timeline.get("sprites", []):
        add(item.get("sprite_id"), "sprite")


def extract_batch(source_root: Path, output_root: Path, max_files: int,
                  max_source_bytes: int, max_output_bytes: int,
                  include_list: Path | None = None,
                  sprite_key_prefix: str = "sprites") -> dict[str, Any]:
    source_root = source_root.resolve()
    output_root = output_root.absolute()
    resolved_output = output_root.resolve()
    if (resolved_output == source_root or resolved_output in source_root.parents
            or source_root in resolved_output.parents):
        raise ValueError("SWF source and output directories must not overlap")
    if max_files < 1 or max_source_bytes < 1 or max_output_bytes < 1:
        raise ValueError("batch file and byte limits must be positive")
    prefix = PurePosixPath(sprite_key_prefix)
    if (prefix.is_absolute() or not sprite_key_prefix or "\\" in sprite_key_prefix
            or any(part in ("", ".", "..") for part in prefix.parts)):
        raise ValueError("invalid sprite key prefix")
    sprite_key_prefix = prefix.as_posix()
    output_root.mkdir(parents=True, exist_ok=True)
    candidates = resolve_candidates(source_root, include_list)
    records: list[dict[str, Any]] = []
    used = 0
    output_limit = min(max_output_bytes, MAX_TOTAL_OUTPUT_BYTES)
    for source in candidates:
        if len(records) >= max_files:
            break
        size = source.stat().st_size
        relative = source.relative_to(source_root).as_posix()
        if size > min(max_source_bytes, MAX_SOURCE_BYTES):
            records.append({"source": relative, "status": "skipped",
                            "reason": "source-size-limit", "bytes": size})
            continue
        key = source_key(relative)
        destination = output_root / key
        staging = Path(tempfile.mkdtemp(prefix=f".{key}.staging-", dir=output_root))
        try:
            source_limit = min(max_source_bytes, MAX_SOURCE_BYTES)
            raw = _read_swf_file(source, source_limit)
            remaining_output = output_limit - used
            try:
                bitmap_manifest = extract_bytes(
                    raw, staging / "bitmaps", relative,
                    max_output_bytes=min(remaining_output, MAX_BITMAP_OUTPUT_BYTES),
                )
            except ExtractError as exc:
                if "bitmap extraction output size limit" not in str(exc):
                    raise
                records.append({"source": relative, "namespace": key, "status": "skipped",
                                "reason": "aggregate-output-limit", "bytes": size})
                continue
            timeline = extract_timeline(raw, relative)
            shapes = extract_shapes(raw, relative)
            _validate_character_ids(bitmap_manifest, timeline, shapes)
            shape_content = json.dumps(shapes, indent=2, ensure_ascii=False) + "\n"
            timeline_content = json.dumps(timeline, indent=2, ensure_ascii=False) + "\n"
            bitmap_bytes = directory_size(staging)
            manifest_bytes = (len(shape_content.encode("utf-8"))
                              + len(timeline_content.encode("utf-8")))
            produced = bitmap_bytes + manifest_bytes
            if used + produced > output_limit:
                records.append({"source": relative, "namespace": key, "status": "skipped",
                                "reason": "aggregate-output-limit", "bytes": size,
                                "candidate_output_bytes": produced})
                continue
            shapes_dir = staging / "shapes"
            shapes_dir.mkdir(parents=True, exist_ok=True)
            (shapes_dir / "manifest.json").write_text(shape_content, encoding="utf-8")
            timeline_dir = staging / "timeline"
            timeline_dir.mkdir(parents=True, exist_ok=True)
            timeline_path = timeline_dir / "manifest.json"
            timeline_path.write_text(timeline_content, encoding="utf-8")
            _publish_directory(staging, destination)
            used += produced
            records.append({
                "source": relative, "sprite_key": f"{sprite_key_prefix}/{Path(relative).name}",
                "namespace": key, "status": "extracted",
                "bitmap_manifest": f"{key}/bitmaps/manifest.json",
                "timeline_manifest": f"{key}/timeline/manifest.json",
                "shape_manifest": f"{key}/shapes/manifest.json",
                "source_sha256": hashlib.sha256(raw).hexdigest(),
                "bitmap_count": bitmap_manifest["bitmap_count"],
                "sprite_count": timeline["sprite_count"],
                "shape_count": shapes["shape_count"],
                "shape_unsupported_count": shapes["unsupported_count"],
                "shape_edge_count": shapes["edge_count"],
                "root_frame_count": timeline["root_timeline"]["frame_count"],
                "output_bytes": produced,
            })
        except (OSError, ExtractError, ShapeError, TimelineError, ValueError) as exc:
            records.append({"source": relative, "namespace": key, "status": "error",
                            "reason": str(exc)[:500]})
        finally:
            if staging.exists():
                shutil.rmtree(staging, ignore_errors=True)
    result = {
        "schema_version": 1,
        "source_root": str(source_root),
        "namespace_rule": "relative-source-path plus SHA-256 prefix; character IDs remain source-local",
        "processed_count": len(records),
        "extracted_count": sum(item["status"] == "extracted" for item in records),
        "bitmap_count": sum(item.get("bitmap_count", 0) for item in records),
        "sprite_count": sum(item.get("sprite_count", 0) for item in records),
        "shape_count": sum(item.get("shape_count", 0) for item in records),
        "shape_edge_count": sum(item.get("shape_edge_count", 0) for item in records),
        "shape_unsupported_count": sum(item.get("shape_unsupported_count", 0) for item in records),
        "output_bytes": used,
        "output_limit_bytes": output_limit,
        "sources": records,
    }
    _atomic_write(output_root / "catalog.json",
                  json.dumps(result, indent=2, ensure_ascii=False) + "\n")
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True, help="Root directory containing SWF files")
    parser.add_argument("--output", type=Path, required=True, help="Output directory")
    parser.add_argument("--max-files", type=int, default=24)
    parser.add_argument("--max-source-bytes", type=int, default=32 * 1024 * 1024)
    parser.add_argument("--max-output-bytes", type=int, default=MAX_TOTAL_OUTPUT_BYTES)
    parser.add_argument("--include-list", type=Path,
                        help="Optional UTF-8 file of source-relative SWF paths, one per line")
    parser.add_argument("--sprite-key-prefix", default="sprites",
                        help="Namespace prefix written to runtime sprite keys")
    args = parser.parse_args()
    if not args.source.is_dir():
        parser.error(f"source directory does not exist: {args.source}")
    if args.max_files < 1 or args.max_files > 500:
        parser.error("--max-files must be between 1 and 500")
    if args.max_source_bytes < 1 or args.max_output_bytes < 1:
        parser.error("byte limits must be positive")
    if args.include_list is not None and not args.include_list.is_file():
        parser.error(f"include list does not exist: {args.include_list}")
    try:
        result = extract_batch(args.source.resolve(), args.output.resolve(), args.max_files,
                               args.max_source_bytes, args.max_output_bytes, args.include_list,
                               args.sprite_key_prefix)
    except (OSError, ValueError) as exc:
        parser.error(str(exc))
    print(f"Processed {result['processed_count']} SWFs; extracted {result['extracted_count']}; "
          f"{result['bitmap_count']} bitmaps; {result['sprite_count']} nested sprites.")
    print(f"Catalog: {args.output.resolve() / 'catalog.json'}")
    return 0 if all(item["status"] != "error" for item in result["sources"]) else 1


if __name__ == "__main__":
    raise SystemExit(main())
