"""Reject changes outside the font path adapter and non-strict providers."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.native_paths import WEAK, check_provider, check_unit


class FontPaths(unittest.TestCase):
    def test_path_delta(self):
        native = {"_FT_Init_FreeType", "_FcConfigAppFontAddFile"}
        original = native | {WEAK, "_strncmp"}
        check_unit(original, native)
        for changed in (native | {WEAK}, native | {"_other"}, native - {"_FT_Init_FreeType"}):
            with self.assertRaises(ValueError):
                check_unit(original, changed)
        with self.assertRaises(ValueError):
            check_unit(native, native)

    def test_provider(self):
        check_provider([("_malloc", 1, False)])
        for rows in ([], [("_malloc", -2, False)], [("_malloc", 1, True)]):
            with self.assertRaises(ValueError):
                check_provider(rows)
