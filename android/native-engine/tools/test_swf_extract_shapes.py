"""Synthetic tests for non-executing SWF vector shape extraction."""
import hashlib
import struct
import tempfile
import unittest
from pathlib import Path

from swf_extract_shapes import ShapeError, extract_shapes, parse_shape


class BitWriter:
    def __init__(self):
        self.bits = []

    def write(self, value, count):
        for shift in range(count - 1, -1, -1):
            self.bits.append((value >> shift) & 1)

    def signed(self, value, count):
        self.write(value & ((1 << count) - 1), count)

    def align(self):
        while len(self.bits) % 8:
            self.bits.append(0)

    def bytes(self):
        self.align()
        out = bytearray()
        for index in range(0, len(self.bits), 8):
            value = 0
            for bit in self.bits[index:index + 8]:
                value = (value << 1) | bit
            out.append(value)
        return bytes(out)


def tag(code, payload=b""):
    length = len(payload)
    if length < 63:
        return struct.pack("<H", (code << 6) | length) + payload
    return struct.pack("<HI", (code << 6) | 63, length) + payload


def movie(tags):
    body = b"\x00" + struct.pack("<HH", 24 * 256, 1) + tags
    return b"FWS" + bytes([10]) + struct.pack("<I", len(body) + 8) + body


def rect(xmin=0, xmax=200, ymin=0, ymax=200):
    bits = BitWriter()
    bits.write(9, 5)
    for value in (xmin, xmax, ymin, ymax):
        bits.signed(value, 9)
    return bits.bytes()


def triangle_shape():
    payload = bytearray(struct.pack("<H", 77))
    payload.extend(rect())
    # One opaque red solid fill and no line styles.
    payload.extend(bytes((1, 0, 255, 0, 0, 0)))
    payload.append(0x10)  # NumFillBits=1, NumLineBits=0.

    records = BitWriter()
    records.write(0, 1)       # StyleChangeRecord.
    records.write(0x05, 5)    # StateFillStyle1 | StateMoveTo.
    records.write(1, 5)       # MoveBits.
    records.signed(0, 1)
    records.signed(0, 1)
    records.write(1, 1)       # FillStyle1 = 1.

    def edge(dx, dy):
        records.write(1, 1)   # EdgeRecord.
        records.write(1, 1)   # StraightEdgeRecord.
        records.write(6, 4)   # NumBits=6+2=8.
        records.write(1, 1)   # GeneralLineFlag.
        records.signed(dx, 8)
        records.signed(dy, 8)

    edge(100, 0)
    edge(-50, 100)
    edge(-50, -100)
    records.write(0, 1)
    records.write(0, 5)       # EndShapeRecord.
    payload.extend(records.bytes())
    return bytes(payload)


class ShapeExtractionTests(unittest.TestCase):
    def test_extracts_solid_fill_and_closed_straight_contour(self):
        shape = parse_shape(triangle_shape(), 2)
        self.assertEqual(shape["character_id"], 77)
        self.assertEqual(shape["fill_style_count"], 1)
        self.assertEqual(shape["edge_count"], 3)
        self.assertEqual(shape["fills"][0]["paint"]["type"], "solid")
        self.assertEqual(shape["fills"][0]["paint"]["color"], {
            "r": 255, "g": 0, "b": 0, "a": 255
        })
        commands = shape["fills"][0]["contours"][0]
        self.assertEqual(commands[0], ["M", 0, 0])
        self.assertEqual(commands[-1], ["Z"])
        self.assertEqual(sum(command[0] == "L" for command in commands), 3)

    def test_exports_shape_manifest_with_source_provenance(self):
        raw = movie(tag(2, triangle_shape()) + tag(0))
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "shapes.json"
            result = extract_shapes(raw, "building.swf")
            output.write_text(__import__("json").dumps(result), encoding="utf-8")
            self.assertEqual(result["shape_count"], 1)
            self.assertEqual(result["source_sha256"], hashlib.sha256(raw).hexdigest())
            self.assertEqual(result["shapes"][0]["character_id"], 77)

    def test_extracts_quadratic_curve_control_points(self):
        payload = bytearray(struct.pack("<H", 78))
        payload.extend(rect())
        payload.extend(bytes((1, 0, 255, 255, 255, 0, 0x10)))
        records = BitWriter()
        records.write(0, 1)
        records.write(0x05, 5)
        records.write(1, 5)
        records.signed(0, 1)
        records.signed(0, 1)
        records.write(1, 1)
        records.write(1, 1)  # EdgeRecord.
        records.write(0, 1)  # CurvedEdgeRecord.
        records.write(6, 4)  # Eight-bit deltas.
        records.signed(50, 8)
        records.signed(50, 8)
        records.signed(50, 8)
        records.signed(-50, 8)
        records.write(0, 1)
        records.write(0, 5)
        payload.extend(records.bytes())
        shape = parse_shape(bytes(payload), 2)
        commands = shape["fills"][0]["contours"][0]
        self.assertEqual(commands[1][0], "Q")
        self.assertEqual(commands[1][1:3], [50, 50])
        self.assertEqual(commands[1][3:5], [100, 0])

    def test_rejects_undefined_fill_style_reference(self):
        malformed = triangle_shape()
        # The first edge's style-change record stores FillStyle1 as a 2-bit index
        # after the initial style-change flags and move coordinates.
        payload = bytearray(malformed)
        reader = BitWriter()
        reader.write(0, 1)
        reader.write(0x05, 5)
        reader.write(1, 5)
        reader.signed(0, 1)
        reader.signed(0, 1)
        reader.write(2, 2)
        replacement = reader.bytes()
        payload[9:10] = replacement
        with self.assertRaisesRegex(ShapeError, "undefined fill style"):
            parse_shape(bytes(payload), 2)

    def test_rejects_truncated_shape_header(self):
        with self.assertRaises(ShapeError):
            parse_shape(b"\x01", 2)

    def test_unsupported_shape_record_is_reported_not_silently_dropped(self):
        # A malformed shape definition is represented in the manifest's unsupported list.
        raw = movie(tag(2, struct.pack("<H", 99)) + tag(0))
        result = extract_shapes(raw, "unsupported.swf")
        self.assertEqual(result["shape_count"], 0)
        self.assertEqual(result["unsupported_count"], 1)
        self.assertEqual(result["unsupported"][0]["character_id"], 99)


if __name__ == "__main__":
    unittest.main()
