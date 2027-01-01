#!/usr/bin/env python3
"""Package a bounded allow-list of original Social Wars MP3 sound assets."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import stat
import tempfile
from pathlib import Path, PurePosixPath
from typing import Any

MAX_FILES = 160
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


def _read_bounded_asset(source: Path, limit: int, relative: str) -> bytes:
    path_info = source.lstat()
    if stat.S_ISLNK(path_info.st_mode):
        raise AudioAssetError(f"audio asset became a symlink while packaging: {relative}")
    with source.open("rb") as stream:
        before = os.fstat(stream.fileno())
        if ((path_info.st_dev, path_info.st_ino) != (before.st_dev, before.st_ino)
                or not stat.S_ISREG(before.st_mode) or before.st_size <= 0 or before.st_size > limit):
            raise AudioAssetError(f"audio asset size or identity is invalid: {relative}")
        raw = stream.read(limit + 1)
        after = os.fstat(stream.fileno())
    if (len(raw) != before.st_size or len(raw) > limit
            or (before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns)
            != (after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns)):
        raise AudioAssetError(f"audio asset changed while packaging: {relative}")
    return raw


def _publish_directory(staging: Path, destination: Path) -> None:
    if destination.is_symlink() or (destination.exists() and not destination.is_dir()):
        raise AudioAssetError("audio output must be a real directory, not a symlink or file")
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


def package_assets(source_root: Path, output_root: Path, include_list: Path) -> dict[str, Any]:
    source_root = source_root.resolve()
    output_root = output_root.absolute()
    resolved_output = output_root.resolve()
    if (resolved_output == source_root or source_root in resolved_output.parents
            or resolved_output in source_root.parents):
        raise AudioAssetError("audio source and output directories must not overlap")
    assets = resolve_assets(source_root, include_list)
    planned_total = 0
    for relative, source in assets:
        size = source.stat().st_size
        if size <= 0 or size > MAX_FILE_BYTES:
            raise AudioAssetError(f"audio asset size is outside limits: {relative}")
        planned_total += size
        if planned_total > MAX_TOTAL_BYTES:
            raise AudioAssetError("curated audio package exceeds aggregate byte limit")

    output_root.parent.mkdir(parents=True, exist_ok=True)
    staging = Path(tempfile.mkdtemp(prefix=f".{output_root.name}.staging-", dir=output_root.parent))
    try:
        records = []
        total = 0
        for relative, source in assets:
            raw = _read_bounded_asset(source, MAX_FILE_BYTES, relative)
            if total + len(raw) > MAX_TOTAL_BYTES:
                raise AudioAssetError("curated audio package exceeds aggregate byte limit")
            target = staging.joinpath(*PurePosixPath(relative).parts)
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
        (staging / "manifest.json").write_text(
            json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
        )
        _publish_directory(staging, output_root)
        return manifest
    finally:
        if staging.exists():
            shutil.rmtree(staging, ignore_errors=True)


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
