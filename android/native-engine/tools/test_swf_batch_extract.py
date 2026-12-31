"""Tests for collision-free, bounded batch SWF extraction."""
import json
import struct
import tempfile
import unittest
from pathlib import Path

from swf_batch_extract import extract_batch, source_key


def tag(code, payload=b""):
    return struct.pack("<H", (code << 6) | len(payload)) + payload


def minimal_movie():
    body = b"\x00" + struct.pack("<HH", 24 * 256, 1) + tag(1) + tag(0)
    return b"FWS" + bytes([10]) + struct.pack("<I", len(body) + 8) + body


def tiny_jpeg():
    return (b"\xff\xd8\xff\xc0\x00\x0b\x08"
            b"\x00\x01\x00\x01\x01\x01\x11\x00\xff\xd9")


class BatchExtractionTests(unittest.TestCase):
    def test_source_namespaces_are_stable_and_path_specific(self):
        first = source_key("units/tank.swf")
        self.assertEqual(first, source_key("units/tank.swf"))
        self.assertNotEqual(first, source_key("buildings/tank.swf"))

    def test_extracts_sources_into_separate_namespaces(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "source"
            output = Path(temporary) / "output"
            (root / "units").mkdir(parents=True)
            (root / "buildings").mkdir(parents=True)
            (root / "units" / "tank.swf").write_bytes(minimal_movie())
            (root / "buildings" / "tank.swf").write_bytes(minimal_movie())

            catalog = extract_batch(root, output, 10, 1024 * 1024, 4 * 1024 * 1024)

            self.assertEqual(catalog["extracted_count"], 2)
            self.assertEqual(catalog["processed_count"], 2)
            namespaces = [item["namespace"] for item in catalog["sources"]]
            self.assertEqual(len(set(namespaces)), 2)
            for namespace in namespaces:
                self.assertTrue((output / namespace / "bitmaps" / "manifest.json").is_file())
                self.assertTrue((output / namespace / "timeline" / "manifest.json").is_file())
                shape_manifest = output / namespace / "shapes" / "manifest.json"
                self.assertTrue(shape_manifest.is_file())
                self.assertEqual(json.loads(shape_manifest.read_text(encoding="utf-8"))["shape_count"], 0)
            saved = json.loads((output / "catalog.json").read_text(encoding="utf-8"))
            self.assertEqual(saved["extracted_count"], 2)
            self.assertEqual(saved["shape_count"], 0)


    def test_include_list_selects_assets_and_exports_namespaced_manifest_paths(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "source"
            output = Path(temporary) / "output"
            root.mkdir()
            (root / "house.swf").write_bytes(minimal_movie())
            (root / "tank.swf").write_bytes(minimal_movie())
            include_list = Path(temporary) / "runtime-sprites.txt"
            include_list.write_text("# curated\nhouse.swf\n", encoding="utf-8")

            catalog = extract_batch(root, output, 10, 1024 * 1024, 4 * 1024 * 1024, include_list)
            self.assertEqual(catalog["extracted_count"], 1)
            item = catalog["sources"][0]
            self.assertEqual(item["sprite_key"], "sprites/house.swf")
            self.assertEqual(item["bitmap_manifest"], f"{item['namespace']}/bitmaps/manifest.json")
            self.assertEqual(item["timeline_manifest"], f"{item['namespace']}/timeline/manifest.json")
            self.assertTrue((output / item["bitmap_manifest"]).is_file())
            self.assertTrue((output / item["timeline_manifest"]).is_file())

    def test_custom_sprite_key_prefix_keeps_effects_separate(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "source"
            output = Path(temporary) / "output"
            root.mkdir()
            (root / "b.explosion.swf").write_bytes(minimal_movie())
            include_list = Path(temporary) / "runtime-fx.txt"
            include_list.write_text("b.explosion.swf\n", encoding="utf-8")

            catalog = extract_batch(
                root, output, 10, 1024 * 1024, 4 * 1024 * 1024,
                include_list, "fx"
            )
            self.assertEqual(catalog["sources"][0]["sprite_key"], "fx/b.explosion.swf")

    def test_include_list_rejects_parent_path_traversal(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "source"
            output = Path(temporary) / "output"
            root.mkdir()
            include_list = Path(temporary) / "runtime-sprites.txt"
            include_list.write_text("../outside.swf\n", encoding="utf-8")
            with self.assertRaises(ValueError):
                extract_batch(root, output, 10, 1024 * 1024, 4 * 1024 * 1024, include_list)

    def test_skips_bitmap_output_before_exceeding_batch_budget(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "source"
            output = Path(temporary) / "output"
            root.mkdir()
            payload = struct.pack("<H", 7) + tiny_jpeg()
            body = b"\x00" + struct.pack("<HH", 24 * 256, 1) + tag(21, payload) + tag(0)
            raw = b"FWS" + bytes([10]) + struct.pack("<I", len(body) + 8) + body
            (root / "bitmap.swf").write_bytes(raw)

            catalog = extract_batch(root, output, 10, 1024 * 1024, 1)

            self.assertEqual(catalog["extracted_count"], 0)
            self.assertEqual(catalog["sources"][0]["status"], "skipped")
            self.assertEqual(catalog["sources"][0]["reason"], "aggregate-output-limit")
            self.assertFalse((output / catalog["sources"][0]["namespace"]).exists())

    def test_skips_sources_over_configured_size_limit(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "source"
            output = Path(temporary) / "output"
            root.mkdir()
            (root / "large.swf").write_bytes(minimal_movie() + b"x" * 100)
            catalog = extract_batch(root, output, 10, 32, 1024)
            self.assertEqual(catalog["extracted_count"], 0)
            self.assertEqual(catalog["sources"][0]["reason"], "source-size-limit")


if __name__ == "__main__":
    unittest.main()
