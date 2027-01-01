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

    def test_packages_full_140_file_catalogue_within_count_limit(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            output = root / "output"
            source.mkdir()
            names = []
            for index in range(140):
                name = f"sound_{index:03d}.mp3"
                (source / name).write_bytes(b"small-mp3-payload")
                names.append(name)
            include = root / "include.txt"
            include.write_text("\\n".join(names) + "\\n", encoding="utf-8")

            manifest = package_assets(source, output, include)

            self.assertEqual(manifest["file_count"], 140)
            self.assertEqual(len(manifest["files"]), 140)
            self.assertEqual(len(list(output.glob("*.mp3"))), 140)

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

    def test_failed_package_preserves_previous_output(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            output = root / "output"
            source.mkdir()
            output.mkdir()
            (output / "previous.txt").write_text("last good package", encoding="utf-8")
            (source / "too-large.mp3").write_bytes(b"x" * (4 * 1024 * 1024 + 1))
            include = root / "include.txt"
            include.write_text("too-large.mp3\n", encoding="utf-8")

            with self.assertRaises(AudioAssetError):
                package_assets(source, output, include)

            self.assertEqual((output / "previous.txt").read_text(encoding="utf-8"),
                             "last good package")

    def test_successful_package_replaces_old_output_as_a_whole(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            output = root / "output"
            source.mkdir()
            output.mkdir()
            (output / "stale.txt").write_text("stale", encoding="utf-8")
            (source / "click.mp3").write_bytes(b"mp3-data")
            include = root / "include.txt"
            include.write_text("click.mp3\n", encoding="utf-8")

            package_assets(source, output, include)

            self.assertFalse((output / "stale.txt").exists())
            self.assertTrue((output / "click.mp3").is_file())
            self.assertTrue((output / "manifest.json").is_file())

    def test_rejects_output_symlink_without_touching_target(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            target = root / "target"
            output = root / "output"
            source.mkdir()
            target.mkdir()
            (target / "keep.txt").write_text("keep", encoding="utf-8")
            try:
                output.symlink_to(target, target_is_directory=True)
            except (OSError, NotImplementedError):
                self.skipTest("directory symlinks are unavailable")
            (source / "click.mp3").write_bytes(b"mp3")
            include = root / "include.txt"
            include.write_text("click.mp3\n", encoding="utf-8")

            with self.assertRaises(AudioAssetError):
                package_assets(source, output, include)

            self.assertEqual((target / "keep.txt").read_text(encoding="utf-8"), "keep")

    def test_rejects_source_directory_as_output(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            source.mkdir()
            original = source / "click.mp3"
            original.write_bytes(b"original audio")
            include = root / "include.txt"
            include.write_text("click.mp3\n", encoding="utf-8")

            with self.assertRaisesRegex(AudioAssetError, "must not overlap"):
                package_assets(source, source, include)

            self.assertEqual(original.read_bytes(), b"original audio")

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
