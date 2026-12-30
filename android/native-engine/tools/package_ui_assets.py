#!/usr/bin/env python3
"""Package an explicit, bounded set of original Social Wars UI/background images."""
from __future__ import annotations

import argparse
import hashlib
import json
import shutil
from pathlib import Path, PurePosixPath
from typing import Any

MAX_FILES = 300
MAX_FILE_BYTES = 8 * 1024 * 1024
MAX_TOTAL_BYTES = 12 * 1024 * 1024
ALLOWED_EXTENSIONS = {".png", ".jpg", ".jpeg"}


class UiAssetError(ValueError):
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
                or Path(relative).suffix.lower() not in ALLOWED_EXTENSIONS):
            raise UiAssetError(f"invalid UI asset path at line {line_number}: {relative}")
        normalized = path.as_posix()
        if normalized in seen:
            continue
        source = source_root.joinpath(*path.parts)
        if source.is_symlink() or not source.is_file():
            raise UiAssetError(f"UI asset is missing or is a symlink: {relative}")
        resolved = source.resolve()
        if source_root not in resolved.parents:
            raise UiAssetError(f"UI asset escapes source directory: {relative}")
        seen.add(normalized)
        result.append((normalized, resolved))
        if len(result) > MAX_FILES:
            raise UiAssetError("UI asset count exceeds the configured limit")
    return result


def package_assets(source_root: Path, output_root: Path, include_list: Path) -> dict[str, Any]:
    source_root = source_root.resolve()
    output_root.mkdir(parents=True, exist_ok=True)
    if output_root.exists():
        for child in output_root.iterdir():
            if child.is_dir() and not child.is_symlink():
                shutil.rmtree(child)
            else:
                child.unlink()

    records: list[dict[str, Any]] = []
    total = 0
    for relative, source in resolve_assets(source_root, include_list):
        size = source.stat().st_size
        if size <= 0 or size > MAX_FILE_BYTES:
            raise UiAssetError(f"UI asset size is outside limits: {relative} ({size} bytes)")
        if total + size > MAX_TOTAL_BYTES:
            raise UiAssetError("curated UI package exceeds aggregate byte limit")
        raw = source.read_bytes()
        destination = output_root.joinpath(*PurePosixPath(relative).parts)
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(raw)
        records.append({
            "path": relative,
            "bytes": len(raw),
            "sha256": hashlib.sha256(raw).hexdigest(),
            "format": source.suffix.lower().lstrip("."),
        })
        total += len(raw)

    manifest = {
        "schema_version": 1,
        "source_root": source_root.name,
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
        manifest = package_assets(args.source, args.output, args.include_list)
    except (OSError, UiAssetError) as exc:
        parser.error(str(exc))
    print(f"Packaged {manifest['file_count']} original UI images ({manifest['total_bytes']} bytes)")
    print(f"Manifest: {args.output / 'manifest.json'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
