"""Regression for retail level PAKs with a short length in the nested SWF."""
import struct
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from prepare_art import swf_for_export, svg_frame_bounds


class MovieBoundary(unittest.TestCase):
    def test_export_origin_includes_nested_extents(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "frame.svg"
            svg = '<svg width="1517.25px" height="681.35px"><g transform="matrix(1, 0, 0, 1, 472.45, 457.85)"/></svg>'
            path.write_text(svg)
            self.assertEqual(svg_frame_bounds(path), [-472.45, -457.85, 1044.8, 223.5])
            path.write_text(svg.replace("matrix(1", "matrix(2"))
            with self.assertRaises(ValueError):
                svg_frame_bounds(path)

    def test_follows_tag_lengths_to_the_real_end(self):
        header = b"FWS\x06" + struct.pack("<I", 22) + b"\x08\x00\x00\x1e\x01\x00"
        # An image can itself contain bytes that look like ShowFrame, End and padding.
        image = b"\x40\x00\x00\x00\xcd" + bytes(70)
        long_tag = struct.pack("<HI", (148 << 6) | 63, len(image)) + image
        movie = header + long_tag + b"\x40\x00\x00\x00"
        result = swf_for_export(movie + b"\xcd\x00\x00")
        self.assertEqual(result, movie[:4] + struct.pack("<I", len(movie)) + movie[8:])
        self.assertEqual(swf_for_export(result), result)
        with self.assertRaises(ValueError):
            swf_for_export(movie[:-2])  # no top-level End
        with self.assertRaises(ValueError):
            swf_for_export(movie[:-8])  # truncated tag data
        with self.assertRaises(ValueError):
            swf_for_export(movie[:12] + b"\x02\x00" + movie[14:])  # missing frame


if __name__ == "__main__":
    unittest.main()
