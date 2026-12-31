"""Synthetic tests for SWF timeline extraction."""
import struct
import unittest
from unittest.mock import patch

from swf_timeline import TimelineError, extract_timeline


def tag(code, payload=b""):
    length = len(payload)
    if length < 63:
        return struct.pack("<H", (code << 6) | length) + payload
    return struct.pack("<HI", (code << 6) | 63, length) + payload


def movie(tags):
    body = b"\x00" + struct.pack("<HH", 24 * 256, 1) + tags
    return b"FWS" + bytes([10]) + struct.pack("<I", len(body) + 8) + body


class TimelineExtractionTests(unittest.TestCase):
    def test_rejects_timeline_manifest_above_output_limit(self):
        with patch("swf_timeline.MAX_OUTPUT_BYTES", 1):
            with self.assertRaisesRegex(TimelineError, "output size limit"):
                extract_timeline(movie(tag(1) + tag(0)), "large-manifest.swf")

    def test_rejects_timeline_frame_count_before_manifest_growth(self):
        with patch("swf_timeline.MAX_TIMELINE_FRAMES", 1):
            with self.assertRaisesRegex(TimelineError, "frame count exceeds"):
                extract_timeline(movie(tag(1) + tag(1) + tag(0)))

    def test_rejects_timeline_event_count_before_manifest_growth(self):
        placement = bytes([0x02]) + struct.pack("<HH", 1, 77)
        root = tag(26, placement) + tag(26, placement) + tag(1) + tag(0)
        with patch("swf_timeline.MAX_TIMELINE_EVENTS", 1):
            with self.assertRaisesRegex(TimelineError, "event count exceeds"):
                extract_timeline(movie(root))

    def test_rejects_nested_sprite_count_before_manifest_growth(self):
        sprite = struct.pack("<HH", 99, 1) + tag(1) + tag(0)
        with patch("swf_timeline.MAX_TIMELINE_SPRITES", 0):
            with self.assertRaisesRegex(TimelineError, "sprite count exceeds"):
                extract_timeline(movie(tag(39, sprite) + tag(1) + tag(0)))

    def test_rejects_duplicate_sprite_character_ids(self):
        sprite_a = struct.pack("<HH", 99, 1) + tag(1) + tag(0)
        sprite_b = struct.pack("<HH", 99, 1) + tag(1) + tag(0)
        with self.assertRaisesRegex(TimelineError, "duplicate SWF sprite character ID"):
            extract_timeline(movie(tag(39, sprite_a) + tag(39, sprite_b) + tag(1) + tag(0)))

    def test_rejects_tag_above_shared_payload_limit(self):
        with patch("swf_timeline.MAX_TAG_BYTES", 1):
            with self.assertRaisesRegex(TimelineError, "tag length exceeds safety limit"):
                extract_timeline(movie(tag(43, b"label") + tag(1) + tag(0)))

    def test_rejects_root_timeline_without_end_tag(self):
        with self.assertRaisesRegex(TimelineError, "missing its End tag"):
            extract_timeline(movie(tag(1)), "missing-end.swf")

    def test_rejects_nested_sprite_without_end_tag(self):
        sprite = struct.pack("<HH", 99, 1) + tag(1)
        with self.assertRaisesRegex(TimelineError, "missing its End tag"):
            extract_timeline(movie(tag(39, sprite) + tag(1) + tag(0)))

    def test_rejects_root_timeline_bytes_after_end_tag(self):
        with self.assertRaisesRegex(TimelineError, "bytes after its End tag"):
            extract_timeline(movie(tag(0) + b"trailing"), "trailing.swf")

    def test_rejects_nested_sprite_bytes_after_end_tag(self):
        sprite = struct.pack("<HH", 99, 1) + tag(1) + tag(0) + b"x"
        with self.assertRaisesRegex(TimelineError, "bytes after its End tag"):
            extract_timeline(movie(tag(39, sprite) + tag(1) + tag(0)))

    def test_rejects_end_tag_with_payload(self):
        with self.assertRaisesRegex(TimelineError, "must not contain a payload"):
            extract_timeline(movie(tag(0, b"x")), "bad-end.swf")

    def test_extracts_root_and_nested_sprite_placements(self):
        nested = (
            tag(26, bytes([0x02]) + struct.pack("<HH", 4, 123))
            + tag(43, b"walk\x00")
            + tag(1)
            + tag(0)
        )
        sprite = struct.pack("<HH", 99, 1) + nested
        root = (
            tag(39, sprite)
            + tag(26, bytes([0x02]) + struct.pack("<HH", 1, 77))
            + tag(1)
            + tag(0)
        )
        result = extract_timeline(movie(root), "timeline.swf")
        self.assertEqual(result["root_timeline"]["frame_count"], 1)
        self.assertEqual(result["root_timeline"]["frames"][0]["events"][0]["character_id"], 77)
        self.assertEqual(result["sprite_count"], 1)
        frame = result["sprites"][0]["frames"][0]
        self.assertEqual(frame["label"], "walk")
        self.assertEqual(frame["events"][0]["character_id"], 123)
        self.assertEqual(frame["events"][0]["depth"], 4)

    def test_reports_root_frame_count_mismatch(self):
        raw = bytearray(movie(tag(1) + tag(0)))
        # Frame count is the second UI16 after the frame RECT and frame rate.
        struct.pack_into("<H", raw, 11, 3)
        result = extract_timeline(bytes(raw))
        self.assertEqual(result["root_timeline"]["frame_count"], 1)
        self.assertEqual(result["root_timeline"]["declared_frame_count"], 3)
        self.assertFalse(result["root_timeline"]["frame_count_matches_declared"])

    def test_reports_sprite_frame_count_mismatch(self):
        sprite = struct.pack("<HH", 99, 2) + tag(1) + tag(0)
        result = extract_timeline(movie(tag(39, sprite) + tag(1) + tag(0)))
        self.assertEqual(result["sprites"][0]["frame_count"], 1)
        self.assertEqual(result["sprites"][0]["declared_frame_count"], 2)
        self.assertFalse(result["sprites"][0]["frame_count_matches_declared"])

    def test_extracts_place_object_matrix(self):
        placement = bytes([0x06]) + struct.pack("<HH", 3, 88) + b"\x00"
        result = extract_timeline(movie(tag(26, placement) + tag(1) + tag(0)))
        event = result["root_timeline"]["frames"][0]["events"][0]
        self.assertEqual(event["character_id"], 88)
        self.assertEqual(event["matrix"]["scale_x"], 1.0)
        self.assertEqual(event["matrix"]["translate_x_twips"], 0)

    def test_extracts_place_object3_class_and_transform(self):
        placement = bytes([0x06, 0x08]) + struct.pack("<H", 2) + b"Enemy\x00" + struct.pack("<H", 99) + b"\x00"
        result = extract_timeline(movie(tag(70, placement) + tag(1) + tag(0)))
        event = result["root_timeline"]["frames"][0]["events"][0]
        self.assertEqual(event["place_object_version"], 3)
        self.assertEqual(event["class_name"], "Enemy")
        self.assertEqual(event["character_id"], 99)
        self.assertEqual(event["matrix"]["scale_y"], 1.0)

    def test_place_object3_filter_list_is_preserved_as_opaque_length(self):
        placement = bytes([0x02, 0x01]) + struct.pack("<H", 2) + struct.pack("<H", 101) + b"filter-data"
        result = extract_timeline(movie(tag(70, placement) + tag(1) + tag(0)))
        event = result["root_timeline"]["frames"][0]["events"][0]
        self.assertTrue(event["filter_list_omitted"])
        self.assertEqual(event["remaining_optional_data_bytes"], len(b"filter-data"))

    def test_rejects_unterminated_frame_label_inside_tag(self):
        result_tags = tag(43, b"broken") + tag(1) + tag(0)
        with self.assertRaises(TimelineError):
            extract_timeline(movie(result_tags))

    def test_extracts_legacy_place_object(self):
        placement = struct.pack("<HH", 55, 6) + b"\x00"
        result = extract_timeline(movie(tag(4, placement) + tag(1) + tag(0)))
        event = result["root_timeline"]["frames"][0]["events"][0]
        self.assertEqual(event["character_id"], 55)
        self.assertEqual(event["depth"], 6)
        self.assertEqual(event["place_object_version"], 1)

    def test_extracts_legacy_remove_object(self):
        removal = struct.pack("<HH", 55, 6)
        result = extract_timeline(movie(tag(5, removal) + tag(1) + tag(0)))
        event = result["root_timeline"]["frames"][0]["events"][0]
        self.assertEqual(event["type"], "remove")
        self.assertEqual(event["character_id"], 55)
        self.assertEqual(event["depth"], 6)

    def test_exports_fixed_point_frame_rate(self):
        raw = movie(tag(1) + tag(0))
        result = extract_timeline(raw)
        self.assertEqual(result["frame_rate"], 24.0)
        self.assertEqual(result["declared_frame_count"], 1)

    def test_extracts_remove_object_events(self):
        root = tag(28, struct.pack("<H", 7)) + tag(1) + tag(0)
        result = extract_timeline(movie(root))
        self.assertEqual(result["root_timeline"]["frames"][0]["events"],
                         [{"type": "remove", "depth": 7}])

    def test_rejects_truncated_place_object_matrix(self):
        root = tag(26, bytes([0x04]) + struct.pack("<H", 1)) + tag(1) + tag(0)
        with self.assertRaises(TimelineError):
            extract_timeline(movie(root))


if __name__ == "__main__":
    unittest.main()
