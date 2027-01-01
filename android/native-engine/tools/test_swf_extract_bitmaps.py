"""Synthetic tests for bounded SWF bitmap extraction."""
import json
import lzma
import struct
import tempfile
import unittest
from unittest.mock import patch
import zlib
from pathlib import Path

from swf_extract_bitmaps import (ExtractError, _atomic_write_text, _publish_directory,
                                 _read_swf_file, extract_bytes)


def tag(code, payload=b""):
    n = len(payload)
    if n < 63:
        return struct.pack("<H", (code << 6) | n) + payload
    return struct.pack("<HI", (code << 6) | 63, n) + payload


def movie(tags, compression=b"FWS"):
    body = b"\x00" + struct.pack("<HH", 24 * 256, 1) + tags
    header = compression + bytes([10]) + struct.pack("<I", len(body) + 8)
    return header + (zlib.compress(body) if compression == b"CWS" else body)


def zws_movie(tags):
    body = b"\x00" + struct.pack("<HH", 24 * 256, 1) + tags
    filters = [{"id": lzma.FILTER_LZMA1, "dict_size": 1 << 16,
                "lc": 3, "lp": 0, "pb": 2}]
    compressor = lzma.LZMACompressor(format=lzma.FORMAT_RAW, filters=filters)
    compressed = compressor.compress(body) + compressor.flush()
    prop = (2 * 5 + 0) * 9 + 3
    header = b"ZWS" + bytes([10]) + struct.pack("<I", len(body) + 8)
    return header + struct.pack("<I", len(compressed)) + bytes([prop]) + struct.pack("<I", 1 << 16) + compressed


def tiny_jpeg():
    # A minimal SOF-bearing JPEG header sufficient for dimension parsing.
    return (b"\xff\xd8\xff\xc0\x00\x0b\x08"
            b"\x00\x01\x00\x01\x01\x01\x11\x00"
            b"\xff\xd9")


class BitmapExtractionTests(unittest.TestCase):
    def test_bounded_file_reader_rejects_oversized_input(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "oversized.swf"
            source.write_bytes(b"123456")
            with self.assertRaises(ExtractError):
                _read_swf_file(source, limit=5)

    def test_bounded_file_reader_preserves_input_at_limit(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "bounded.swf"
            source.write_bytes(b"12345")
            self.assertEqual(_read_swf_file(source, limit=5), b"12345")

    def test_bitmap_output_budget_rejects_write_before_creating_file(self):
        payload = struct.pack("<H", 41) + tiny_jpeg()
        raw = movie(tag(21, payload) + tag(0))
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(ExtractError, "output size limit"):
                extract_bytes(raw, Path(tmp), "limited.swf", max_output_bytes=1)
            self.assertFalse((Path(tmp) / "character_00041.jpg").exists())

    def test_atomic_output_replacement_publishes_complete_directory(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            destination = root / "out"
            staging = root / "staging"
            destination.mkdir()
            staging.mkdir()
            (destination / "old.txt").write_text("old", encoding="utf-8")
            (staging / "new.txt").write_text("new", encoding="utf-8")

            _publish_directory(staging, destination)

            self.assertFalse((destination / "old.txt").exists())
            self.assertEqual((destination / "new.txt").read_text(encoding="utf-8"), "new")
            self.assertFalse(staging.exists())

    def test_atomic_output_rejects_symlink_destination(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            target = root / "target"
            staging = root / "staging"
            destination = root / "out"
            target.mkdir()
            staging.mkdir()
            (target / "keep.txt").write_text("keep", encoding="utf-8")
            try:
                destination.symlink_to(target, target_is_directory=True)
            except (OSError, NotImplementedError):
                self.skipTest("directory symlinks are unavailable")
            with self.assertRaisesRegex(ExtractError, "symlink"):
                _publish_directory(staging, destination)
            self.assertEqual((target / "keep.txt").read_text(encoding="utf-8"), "keep")

    def test_atomic_output_restores_previous_directory_on_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            destination = root / "out"
            staging = root / "staging"
            destination.mkdir()
            staging.mkdir()
            (destination / "old.txt").write_text("old", encoding="utf-8")
            (staging / "new.txt").write_text("new", encoding="utf-8")
            real_replace = __import__("os").replace

            def fail_staging_replace(source, target):
                if Path(source) == staging:
                    raise OSError("synthetic publication failure")
                return real_replace(source, target)

            with patch("swf_extract_bitmaps.os.replace", side_effect=fail_staging_replace):
                with self.assertRaises(OSError):
                    _publish_directory(staging, destination)

            self.assertEqual((destination / "old.txt").read_text(encoding="utf-8"), "old")
            self.assertFalse((destination / "new.txt").exists())

    def test_atomic_text_write_replaces_file_after_complete_write(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "manifest.json"
            path.write_text("old", encoding="utf-8")

            _atomic_write_text(path, '{"complete":true}\n')

            self.assertEqual(path.read_text(encoding="utf-8"), '{"complete":true}\n')

    def test_atomic_text_write_preserves_previous_file_on_replace_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "manifest.json"
            path.write_text("previous", encoding="utf-8")
            with patch("swf_extract_bitmaps.os.replace", side_effect=OSError("synthetic rename failure")):
                with self.assertRaises(OSError):
                    _atomic_write_text(path, "replacement")

            self.assertEqual(path.read_text(encoding="utf-8"), "previous")
            self.assertEqual(list(Path(tmp).glob(".manifest.json.staging-*")), [])

    def test_atomic_text_write_rejects_symlink(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            target = root / "target.txt"
            path = root / "manifest.json"
            target.write_text("keep", encoding="utf-8")
            try:
                path.symlink_to(target)
            except (OSError, NotImplementedError):
                self.skipTest("file symlinks are unavailable")

            with self.assertRaisesRegex(ExtractError, "symlink"):
                _atomic_write_text(path, "replacement")
            self.assertEqual(target.read_text(encoding="utf-8"), "keep")

    def test_extracts_bitmap_from_zws_lzma_movie(self):
        payload = struct.pack("<HBHH", 49, 5, 1, 1) + zlib.compress(bytes((0, 1, 2, 3)))
        with tempfile.TemporaryDirectory() as tmp:
            result = extract_bytes(zws_movie(tag(20, payload) + tag(0)), Path(tmp), "zws.swf")
            self.assertEqual(result["compression"], "lzma")
            self.assertEqual(result["bitmap_count"], 1)

    def test_reconstructs_legacy_define_bits_from_jpeg_tables(self):
        tables = b"\\xff\\xd8\\xff\\xdb\\x00\\x04\\x00\\x00\\xff\\xd9"
        image_data = tiny_jpeg()[2:-2]
        jpeg_tables = tag(8, tables)
        define_bits = tag(6, struct.pack("<H", 51) + image_data)
        with tempfile.TemporaryDirectory() as tmp:
            result = extract_bytes(
                movie(jpeg_tables + define_bits + tag(0)),
                Path(tmp),
                "legacy-jpeg.swf"
            )
            self.assertEqual(result["bitmap_count"], 1)
            self.assertEqual(result["bitmaps"][0]["character_id"], 51)
            saved = (Path(tmp) / "character_00051.jpg").read_bytes()
            self.assertTrue(saved.startswith(b"\\xff\\xd8"))
            self.assertTrue(saved.endswith(b"\\xff\\xd9"))
            self.assertEqual(result["unsupported_bitmaps"], [])

    def test_records_define_bits_without_tables_instead_of_silently_dropping(self):
        payload = struct.pack("<H", 52) + b"truncated-jpeg-data"
        with tempfile.TemporaryDirectory() as tmp:
            result = extract_bytes(movie(tag(6, payload) + tag(0)), Path(tmp), "missing-tables.swf")
            self.assertEqual(result["bitmap_count"], 0)
            self.assertEqual(result["unsupported_bitmaps"][0]["character_id"], 52)
            self.assertIn("JPEGTables", result["unsupported_bitmaps"][0]["reason"])

    def test_rejects_zws_dictionary_above_limit(self):
        payload = struct.pack("<HBHH", 50, 5, 1, 1) + zlib.compress(bytes((0, 1, 2, 3)))
        raw = bytearray(zws_movie(tag(20, payload) + tag(0)))
        struct.pack_into("<I", raw, 13, 1 << 30)
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(ExtractError):
                extract_bytes(bytes(raw), Path(tmp), "oversized-dict.swf")

    def test_rejects_root_stream_without_end_tag(self):
        payload = struct.pack("<H", 41) + tiny_jpeg()
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(ExtractError, "missing its End tag"):
                extract_bytes(movie(tag(21, payload)), Path(tmp), "missing-end.swf")

    def test_rejects_bytes_after_root_end_tag(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(ExtractError, "bytes after its End tag"):
                extract_bytes(movie(tag(0) + b"trailing"), Path(tmp), "trailing.swf")

    def test_rejects_trailing_bytes_inside_sprite_stream(self):
        sprite = struct.pack("<HH", 99, 1) + tag(1) + tag(0) + b"x"
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(ExtractError, "bytes after its End tag"):
                extract_bytes(movie(tag(39, sprite) + tag(0)), Path(tmp), "sprite-trailing.swf")

    def test_rejects_end_tag_with_payload(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(ExtractError, "must not contain a payload"):
                extract_bytes(movie(tag(0, b"x")), Path(tmp), "bad-end.swf")

    def test_extracts_jpeg2_and_records_dimensions(self):
        payload = struct.pack("<H", 41) + tiny_jpeg()
        with tempfile.TemporaryDirectory() as tmp:
            result = extract_bytes(movie(tag(21, payload) + tag(0)), Path(tmp), "a.swf")
            item = result["bitmaps"][0]
            self.assertEqual((item["character_id"], item["width"], item["height"]), (41, 1, 1))
            self.assertEqual((Path(tmp) / item["path"]).read_bytes(), tiny_jpeg())

    def test_extracts_jpeg3_alpha_as_validated_png(self):
        jpeg = tiny_jpeg()
        alpha = zlib.compress(b"\x80")
        payload = struct.pack("<HI", 42, len(jpeg)) + jpeg + alpha
        with tempfile.TemporaryDirectory() as tmp:
            result = extract_bytes(movie(tag(35, payload) + tag(0)), Path(tmp), "b.swf")
            item = result["bitmaps"][0]
            self.assertTrue(item["alpha"])
            self.assertTrue((Path(tmp) / item["alpha_payload"]).read_bytes().startswith(b"\x89PNG"))

    def test_extracts_lossless5_to_png(self):
        # Lossless1 format 5 is XRGB; the reserved first byte is ignored.
        payload = struct.pack("<HBHH", 43, 5, 1, 1) + zlib.compress(bytes((0, 12, 34, 56)))
        with tempfile.TemporaryDirectory() as tmp:
            result = extract_bytes(movie(tag(20, payload) + tag(0)), Path(tmp), "c.swf")
            item = result["bitmaps"][0]
            self.assertEqual((item["width"], item["height"], item["format"]), (1, 1, "png"))
            self.assertTrue((Path(tmp) / item["path"]).read_bytes().startswith(b"\x89PNG"))

    def test_lossless_without_alpha_is_marked_opaque(self):
        payload = struct.pack("<HBHH", 47, 5, 1, 1) + zlib.compress(bytes((0, 12, 34, 56)))
        with tempfile.TemporaryDirectory() as tmp:
            result = extract_bytes(movie(tag(20, payload) + tag(0)), Path(tmp), "opaque.swf")
            self.assertFalse(result["bitmaps"][0]["alpha"])

    def test_lossless2_is_marked_as_alpha_capable(self):
        payload = struct.pack("<HBHH", 48, 5, 1, 1) + zlib.compress(bytes((128, 64, 32, 16)))
        with tempfile.TemporaryDirectory() as tmp:
            result = extract_bytes(movie(tag(36, payload) + tag(0)), Path(tmp), "alpha.swf")
            self.assertTrue(result["bitmaps"][0]["alpha"])

    def test_rejects_oversized_declared_bitmap_dimensions(self):
        payload = struct.pack("<HBHH", 44, 5, 5000, 5000) + zlib.compress(b"x")
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(ExtractError):
                extract_bytes(movie(tag(20, payload) + tag(0)), Path(tmp))

    def test_rejects_duplicate_bitmap_character_ids(self):
        payload = struct.pack("<H", 51) + tiny_jpeg()
        raw = movie(tag(21, payload) + tag(21, payload) + tag(0))
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(ExtractError, "duplicate SWF bitmap character ID"):
                extract_bytes(raw, Path(tmp), "duplicate-id.swf")

    def test_rejects_invalid_jpeg_dimensions(self):
        payload = struct.pack("<H", 45) + b"not-jpeg"
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(ExtractError):
                extract_bytes(movie(tag(21, payload) + tag(0)), Path(tmp))

    def test_writes_source_hash_manifest(self):
        payload = struct.pack("<H", 46) + tiny_jpeg()
        raw = movie(tag(21, payload) + tag(0))
        with tempfile.TemporaryDirectory() as tmp:
            result = extract_bytes(raw, Path(tmp), "source.swf")
            manifest = json.loads((Path(tmp) / "manifest.json").read_text())
            self.assertEqual(result["source_sha256"], manifest["source_sha256"])
            self.assertEqual(manifest["source"], "source.swf")


if __name__ == "__main__":
    unittest.main()
