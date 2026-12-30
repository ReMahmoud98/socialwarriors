"""Tests for the bounded original Social Wars audio packager."""
import hashlib
import json
import tempfile
import unittest
from pathlib import Path

from package_audio_assets import AudioAssetError, package_assets


class AudioPackageTests(unittest.TestCase):
    def test_packages_mp3_with_sha256_manifest(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            output = root / "output"
            source.mkdir()
            (source / "click.mp3").write_bytes(b"mp3-sample")
            include = root / "include.txt"
            include.write_text("click.mp3\n", encoding="utf-8")

            manifest = package_assets(source, output, include)
            self.assertEqual(manifest["file_count"], 1)
            self.assertEqual(manifest["total_bytes"], len(b"mp3-sample"))
            saved = json.loads((output / "manifest.json").read_text(encoding="utf-8"))
            self.assertEqual(saved["files"][0]["sha256"], hashlib.sha256(b"mp3-sample").hexdigest())

    def test_rejects_non_mp3_and_parent_traversal(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            source.mkdir()
            include = root / "include.txt"
            for invalid in ("../outside.mp3", "script.js"):
                include.write_text(invalid + "\n", encoding="utf-8")
                with self.assertRaises(AudioAssetError):
                    package_assets(source, root / "output", include)

    def test_rejects_missing_files(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            source.mkdir()
            include = root / "include.txt"
            include.write_text("missing.mp3\n", encoding="utf-8")
            with self.assertRaises(AudioAssetError):
                package_assets(source, root / "output", include)


if __name__ == "__main__":
    unittest.main()
