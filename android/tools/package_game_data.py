#!/usr/bin/env python3
"""Create the compact, offline Social Wars 1.5.4 data archive for Android.

This is packaging tooling only. Game rules and runtime state remain in the Rust core.
Run from a clone of the preserved Social Warriors repository:

    python3 android/tools/package_game_data.py --source . --output ../socialwars-data.zip
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import sys
import zipfile
from typing import Iterable

FLASH_KEEP = {
    "SWLoader.swf",
    "Basesec_1.5.4.swf",
}
TEMPLATE_DIRS = ("img", "avatars", "css")


def iter_files(root: Path) -> Iterable[Path]:
    for path in sorted(root.rglob("*")):
        if path.is_symlink():
            raise RuntimeError(f"Refusing to package symlink: {path}")
        if path.is_file():
            yield path


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def add_tree(archive: zipfile.ZipFile, source_root: Path, paths: list[str], records: list[dict]) -> None:
    for relative in paths:
        root = source_root / relative
        if not root.is_dir():
            raise FileNotFoundError(f"Required source directory is missing: {root}")
        for file_path in iter_files(root):
            rel = file_path.relative_to(source_root).as_posix()
            archive.write(file_path, rel)
            records.append({"path": rel, "size": file_path.stat().st_size, "sha256": sha256_file(file_path)})


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, default=Path("."), help="Preserved repository root")
    parser.add_argument("--output", type=Path, default=Path("../socialwars-data.zip"), help="Output ZIP (must be outside the source repository)")
    args = parser.parse_args()

    source = args.source.resolve()
    output = args.output.resolve()
    if not (source / "config/main.json").is_file():
        parser.error("--source must point to the Social Warriors repository root")
    if output.is_relative_to(source):
        parser.error("--output must be outside the source repository to avoid self-inclusion")

    records: list[dict] = []
    asset_root = source / "assets"
    if not asset_root.is_dir():
        parser.error("source repository is missing assets/")

    asset_directories = [
        name for name in sorted(os.listdir(asset_root))
        if name != "flash" and (asset_root / name).is_dir()
    ]
    output.parent.mkdir(parents=True, exist_ok=True)

    staging = output.with_suffix(output.suffix + ".tmp")
    try:
        with zipfile.ZipFile(
            staging,
            mode="w",
            compression=zipfile.ZIP_DEFLATED,
            compresslevel=1,
            allowZip64=True,
        ) as archive:
            add_tree(archive, source, [f"assets/{name}" for name in asset_directories], records)

            flash_root = asset_root / "flash"
            for name in sorted(FLASH_KEEP):
                path = flash_root / name
                if not path.is_file():
                    raise FileNotFoundError(f"Required Flash file is missing: {path}")
                rel = path.relative_to(source).as_posix()
                archive.write(path, rel)
                records.append({"path": rel, "size": path.stat().st_size, "sha256": sha256_file(path)})

            # Only the runtime assets used by the local Rust router are shipped.
            for required in ["config/main.json"]:
                path = source / required
                if not path.is_file():
                    raise FileNotFoundError(f"Required game config is missing: {path}")
                archive.write(path, required)
                records.append({"path": required, "size": path.stat().st_size, "sha256": sha256_file(path)})

            add_tree(archive, source, ["config/patch", "villages"], records)
            add_tree(archive, source, [f"templates/{name}" for name in TEMPLATE_DIRS], records)

            manifest = {
                "format": 2,
                "game_client": "Basesec_1.5.4.swf",
                "loader": "SWLoader.swf",
                "file_count": len(records),
                "uncompressed_bytes": sum(item["size"] for item in records),
                "files": records,
            }
            archive.writestr(
                "offline_data_manifest.json",
                json.dumps(manifest, indent=2, sort_keys=True).encode("utf-8"),
            )

        staging.replace(output)
    except Exception:
        staging.unlink(missing_ok=True)
        raise

    total = sum(item["size"] for item in records)
    print(f"Created: {output}")
    print(f"Files: {len(records)}")
    print(f"Uncompressed payload: {total:,} bytes ({total / (1024 * 1024):.1f} MiB)")
    print(f"Compressed archive: {output.stat().st_size:,} bytes")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as exc:
        print(f"error: {exc}", file=sys.stderr)
        raise SystemExit(1)
