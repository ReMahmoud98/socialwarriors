"""Tests for the bounded original Social Wars UI asset packager."""
import hashlib
import json
import tempfile
import unittest
from pathlib import Path

from package_ui_assets import UiAssetError, package_assets


class UiAssetPackageTests(unittest.TestCase):
    def test_packages_nested_ui_images_with_hash_manifest(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            output = root / "output"
            (source / "chapters").mkdir(parents=True)
            (source / "button.png").write_bytes(b"png-data")
            (source / "chapters" / "chapter_1.jpg").write_bytes(b"jpeg-data")
            include = root / "include.txt"
            include.write_text("button.png\nchapters/chapter_1.jpg\n", encoding="utf-8")

            result = package_assets(source, output, include)
            self.assertEqual(result["file_count"], 2)
            self.assertEqual(result["total_bytes"], len(b"png-data") + len(b"jpeg-data"))
            manifest = json.loads((output / "manifest.json").read_text(encoding="utf-8"))
            by_path = {item["path"]: item for item in manifest["files"]}
            self.assertEqual(by_path["button.png"]["sha256"], hashlib.sha256(b"png-data").hexdigest())
            self.assertTrue((output / "chapters" / "chapter_1.jpg").is_file())

    def test_failed_package_preserves_previous_output(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            output = root / "output"
            source.mkdir()
            output.mkdir()
            (output / "previous.txt").write_text("last good package", encoding="utf-8")
            (source / "too-large.png").write_bytes(b"x" * (8 * 1024 * 1024 + 1))
            include = root / "include.txt"
            include.write_text("too-large.png\n", encoding="utf-8")

            with self.assertRaises(UiAssetError):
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
            (source / "button.png").write_bytes(b"png-data")
            include = root / "include.txt"
            include.write_text("button.png\n", encoding="utf-8")

            package_assets(source, output, include)

            self.assertFalse((output / "stale.txt").exists())
            self.assertTrue((output / "button.png").is_file())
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
            (source / "button.png").write_bytes(b"png")
            include = root / "include.txt"
            include.write_text("button.png\n", encoding="utf-8")

            with self.assertRaises(UiAssetError):
                package_assets(source, output, include)

            self.assertEqual((target / "keep.txt").read_text(encoding="utf-8"), "keep")

    def test_rejects_source_directory_as_output(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            source.mkdir()
            original = source / "button.png"
            original.write_bytes(b"original image")
            include = root / "include.txt"
            include.write_text("button.png\n", encoding="utf-8")

            with self.assertRaisesRegex(UiAssetError, "must not overlap"):
                package_assets(source, source, include)

            self.assertEqual(original.read_bytes(), b"original image")

    def test_rejects_parent_traversal(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            source.mkdir()
            include = root / "include.txt"
            include.write_text("../outside.png\n", encoding="utf-8")
            with self.assertRaises(UiAssetError):
                package_assets(source, root / "output", include)

    def test_rejects_non_image_formats(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            source.mkdir()
            (source / "script.js").write_text("not an image", encoding="utf-8")
            include = root / "include.txt"
            include.write_text("script.js\n", encoding="utf-8")
            with self.assertRaises(UiAssetError):
                package_assets(source, root / "output", include)


if __name__ == "__main__":
    unittest.main()
