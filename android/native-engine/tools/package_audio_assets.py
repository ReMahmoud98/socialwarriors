#!/usr/bin/env python3
"""Package a bounded allow-list of original Social Wars MP3 sound assets."""
from __future__ import annotations

import argparse
import hashlib
import json
import shutil
from pathlib import Path, PurePosixPath
from typing import Any

MAX_FILES = 48
MAX_FILE_BYTES = 4 * 1024 * 1024
MAX_TOTAL_BYTES = 8 * 1024 * 1024


class AudioAssetError(ValueError):
    pass


def resolve_assets(source_root: Path, include_list: Path) -> list[tuple[str, Path]]:
    result: list[tuple[str, Path]] = []
    seen: set[str] = set()
    for line_number, raw in enumerate(include_list.read_text(encoding="utf-8").splitlines(), 1):
        relative = raw.strip()
        if not relative or relative.startswith("#"):
            continue
        path = PurePosixPath(relative)
        if (path.is_absolute() or "\\" in relative
                or any(part in ("", ".", "..") for part in path.parts)
                or path.suffix.lower() != ".mp3"):
            raise AudioAssetError(f"invalid audio asset path at line {line_number}: {relative}")
        normalized = path.as_posix()
        if normalized in seen:
            continue
        source = source_root.joinpath(*path.parts)
        if source.is_symlink() or not source.is_file():
            raise AudioAssetError(f"audio asset is missing or is a symlink: {relative}")
        resolved = source.resolve()
        if source_root not in resolved.parents:
            raise AudioAssetError(f"audio asset escapes source directory: {relative}")
        seen.add(normalized)
        result.append((normalized, resolved))
        if len(result) > MAX_FILES:
            raise AudioAssetError("audio asset count exceeds safety limit")
    return result


def package_assets(source_root: Path, output_root: Path, include_list: Path) -> dict[str, Any]:
    source_root = source_root.resolve()
    output_root.mkdir(parents=True, exist_ok=True)
    for child in output_root.iterdir():
        if child.is_dir() and not child.is_symlink():
            shutil.rmtree(child)
        else:
            child.unlink()

    records = []
    total = 0
    for relative, source in resolve_assets(source_root, include_list):
        size = source.stat().st_size
        if size <= 0 or size > MAX_FILE_BYTES:
            raise AudioAssetError(f"audio asset size is outside limits: {relative}")
        if total + size > MAX_TOTAL_BYTES:
            raise AudioAssetError("curated audio package exceeds aggregate byte limit")
        raw = source.read_bytes()
        target = output_root.joinpath(*PurePosixPath(relative).parts)
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(raw)
        records.append({
            "path": relative,
            "bytes": len(raw),
            "sha256": hashlib.sha256(raw).hexdigest(),
            "format": "mp3",
        })
        total += len(raw)

    manifest = {
        "schema_version": 1,
        "file_count": len(records),
        "total_bytes": total,
        "files": records,
    }
    (output_root / "manifest.json").write_text(
        json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    return manifest


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--include-list", type=Path, required=True)
    args = parser.parse_args()
    try:
        result = package_assets(args.source, args.output, args.include_list)
    except (OSError, AudioAssetError) as exc:
        parser.error(str(exc))
    print(f"Packaged {result['file_count']} MP3 files ({result['total_bytes']} bytes)")
    print(f"Manifest: {args.output / 'manifest.json'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
