"""Tests for bounded, non-following SWF asset inventory probes."""
import lzma
import struct
import tempfile
import unittest
import zlib
from pathlib import Path
from unittest.mock import patch

from asset_inventory import (
    MAX_DECLARED_SWF_BYTES,
    MAX_HEADER_PROBE_BYTES,
    inventory,
    validate_output_path,
    swf_header,
)


def cws(body: bytes) -> bytes:
    return (b"CWS" + bytes([10]) + struct.pack("<I", len(body) + 8)
            + zlib.compress(body))


def zws(body: bytes) -> bytes:
    filters = [{"id": lzma.FILTER_LZMA1, "dict_size": 1 << 16,
                "lc": 3, "lp": 0, "pb": 2}]
    compressor = lzma.LZMACompressor(format=lzma.FORMAT_RAW, filters=filters)
    compressed = compressor.compress(body) + compressor.flush()
    properties = (2 * 5 + 0) * 9 + 3
    return (b"ZWS" + bytes([10]) + struct.pack("<I", len(body) + 8)
            + struct.pack("<I", len(compressed)) + bytes([properties])
            + struct.pack("<I", 1 << 16) + compressed)


class AssetInventoryTests(unittest.TestCase):
    def test_cws_header_probe_caps_inflated_bytes(self):
        body = b"\x00" + struct.pack("<HH", 24 * 256, 17)
        class FakeDecoder:
            def __init__(self, result):
                self.result = result
                self.max_length = None

            def decompress(self, data, max_length):
                self.max_length = max_length
                return self.result

        fake_decoder = FakeDecoder(body)
        raw = b"CWS" + bytes([10]) + struct.pack("<I", 8 + 2_000_000) + b"compressed"
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "large-header.swf"
            path.write_bytes(raw)
            with patch("asset_inventory.zlib.decompressobj", return_value=fake_decoder):
                result = swf_header(path)
        self.assertEqual(result["frame_rate"], 24.0)
        self.assertEqual(result["frame_count"], 17)
        self.assertEqual(fake_decoder.max_length, MAX_HEADER_PROBE_BYTES)

    def test_cws_real_stream_returns_frame_metadata_with_large_tail(self):
        body = b"\x00" + struct.pack("<HH", 24 * 256, 9) + (b"x" * 2_000_000)
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "large-tail.swf"
            path.write_bytes(cws(body))
            result = swf_header(path)
        self.assertEqual(result["frame_rate"], 24.0)
        self.assertEqual(result["frame_count"], 9)

    def test_zws_header_probe_extracts_frame_metadata_with_bounded_output(self):
        body = b"\x00" + struct.pack("<HH", 24 * 256, 23) + b"x" * 200_000
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "compressed.swf"
            path.write_bytes(zws(body))
            result = swf_header(path)
        self.assertEqual(result["compression"], "lzma")
        self.assertEqual(result["frame_rate"], 24.0)
        self.assertEqual(result["frame_count"], 23)

    def test_zws_probe_rejects_oversized_dictionary_before_decoder_creation(self):
        raw = bytearray(zws(b"\x00" + struct.pack("<HH", 24 * 256, 1)))
        struct.pack_into("<I", raw, 13, 1 << 30)
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "large-dictionary.swf"
            path.write_bytes(bytes(raw))
            with patch("asset_inventory.lzma.LZMADecompressor") as decoder:
                result = swf_header(path)
        decoder.assert_not_called()
        self.assertEqual(result["header_probe_rejected"], "invalid-zws-dictionary-size")

    def test_zws_probe_rejects_compressed_length_mismatch(self):
        raw = bytearray(zws(b"\x00" + struct.pack("<HH", 24 * 256, 1)))
        struct.pack_into("<I", raw, 8, 1)
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "bad-length.swf"
            path.write_bytes(bytes(raw))
            with patch("asset_inventory.lzma.LZMADecompressor") as decoder:
                result = swf_header(path)
        decoder.assert_not_called()
        self.assertEqual(result["header_probe_rejected"], "invalid-zws-compressed-length")

    def test_rejects_impossible_declared_length_before_decompression(self):
        raw = b"CWS" + bytes([10]) + struct.pack("<I", MAX_DECLARED_SWF_BYTES + 1) + b"x"
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "oversized.swf"
            path.write_bytes(raw)
            with patch("asset_inventory.zlib.decompressobj") as decoder:
                result = swf_header(path)
        decoder.assert_not_called()
        self.assertEqual(result["header_probe_rejected"], "declared-size-limit")

    def test_rejects_inventory_output_inside_source_directory(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "assets"
            root.mkdir()
            with self.assertRaisesRegex(ValueError, "outside the source directory"):
                validate_output_path(root, root / "inventory.json")
            with self.assertRaisesRegex(ValueError, "outside the source directory"):
                validate_output_path(root, root)

    def test_inventory_ignores_symlinked_files(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "root"
            root.mkdir()
            (root / "real.bin").write_bytes(b"real")
            outside = Path(temporary) / "outside.bin"
            outside.write_bytes(b"outside")
            link = root / "linked.bin"
            try:
                link.symlink_to(outside)
            except (OSError, NotImplementedError):
                self.skipTest("file symlinks are unavailable")

            result = inventory(root, include_hashes=False)
            self.assertEqual(result["file_count"], 1)
            self.assertEqual(result["assets"][0]["path"], "real.bin")

    def test_fws_nonzero_rect_width_uses_correct_frame_offset(self):
        # Nbits=2 and bounds (0, 1, 0, 1) encode a 2-byte RECT.
        body = bytes((0x10, 0x88)) + struct.pack("<HH", 24 * 256, 13) + b"tail"
        raw = b"FWS" + bytes([10]) + struct.pack("<I", len(body) + 8) + body
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "rect.swf"
            path.write_bytes(raw)
            result = swf_header(path)
        self.assertEqual(result["frame_rate"], 24.0)
        self.assertEqual(result["frame_count"], 13)

    def test_fws_metadata_is_read_without_decoding_payload(self):
        body = b"\x00" + struct.pack("<HH", 24 * 256, 2) + b"tail"
        raw = b"FWS" + bytes([10]) + struct.pack("<I", len(body) + 8) + body
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "plain.swf"
            path.write_bytes(raw)
            result = swf_header(path)
        self.assertEqual(result["frame_count"], 2)


if __name__ == "__main__":
    unittest.main()
