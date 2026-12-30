"""Synthetic SWF parser tests; no game binaries or ActionScript are executed."""

import struct
import unittest
import zlib

from swf_inspect import SwfError, inspect_bytes


def tag(code: int, payload: bytes = b"") -> bytes:
    length = len(payload)
    if length < 63:
        return struct.pack("<H", (code << 6) | length) + payload
    return struct.pack("<HI", (code << 6) | 63, length) + payload


def movie(tags: bytes, compression: bytes = b"FWS") -> bytes:
    body = b"\x00" + struct.pack("<HH", 24 * 256, 1) + tags
    declared = len(body) + 8
    header = compression + bytes([10]) + struct.pack("<I", declared)
    if compression == b"CWS":
        return header + zlib.compress(body)
    return header + body


class SwfInspectorTests(unittest.TestCase):
    def test_reads_uncompressed_timeline_and_bitmap_tags(self) -> None:
        data = movie(tag(21, struct.pack("<H", 17) + b"jpeg") + tag(1) + tag(0))
        report = inspect_bytes(data)
        self.assertEqual(report["compression"], "none")
        self.assertEqual(report["declared_frame_count"], 1)
        self.assertEqual(report["top_level_show_frames"], 1)
        self.assertEqual(report["asset_counts"]["bitmaps"], 1)
        self.assertEqual(report["tags"][0]["character_id"], 17)

    def test_reads_zlib_compressed_movie(self) -> None:
        report = inspect_bytes(movie(tag(1) + tag(0), b"CWS"))
        self.assertEqual(report["compression"], "zlib")
        self.assertEqual(report["top_level_show_frames"], 1)

    def test_indexes_nested_sprite_timeline(self) -> None:
        nested = tag(1) + tag(0)
        sprite = struct.pack("<HH", 88, 1) + nested
        report = inspect_bytes(movie(tag(39, sprite) + tag(0)))
        self.assertEqual(report["asset_counts"]["sprites"], 1)
        self.assertEqual(report["top_level_show_frames"], 0)
        self.assertEqual(sum(1 for item in report["tags"] if item["code"] == 1), 1)
        self.assertEqual(report["tags"][1]["depth"], 1)

    def test_rejects_declared_length_mismatch(self) -> None:
        data = bytearray(movie(tag(0)))
        struct.pack_into("<I", data, 4, 999)
        with self.assertRaises(SwfError):
            inspect_bytes(bytes(data))

    def test_rejects_tag_overrun(self) -> None:
        malformed = struct.pack("<H", (21 << 6) | 10) + b"\x00\x00"
        with self.assertRaises(SwfError):
            inspect_bytes(movie(malformed))

    def test_rejects_declared_decoded_size_above_limit(self) -> None:
        data = bytearray(movie(tag(0)))
        struct.pack_into("<I", data, 4, 256 * 1024 * 1024 + 1)
        with self.assertRaisesRegex(SwfError, "declared SWF size"):
            inspect_bytes(bytes(data))

    def test_rejects_cws_output_larger_than_declared_body(self) -> None:
        body = b"\\x00" + struct.pack("<HH", 24 * 256, 1) + tag(0)
        header = b"CWS" + bytes([10]) + struct.pack("<I", len(body) + 7)
        with self.assertRaises(SwfError):
            inspect_bytes(header + zlib.compress(body))

    def test_rejects_invalid_signature(self) -> None:
        with self.assertRaises(SwfError):
            inspect_bytes(b"BAD\x09" + b"\x08\x00\x00\x00")


if __name__ == "__main__":
    unittest.main()
