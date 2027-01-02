"""Consumer controls for TIFF header changes."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.tiff import check_unit


class Tiff(unittest.TestCase):
    def test_consumer(self):
        names = {"_TIFFClientOpen", "_TIFFClose"}
        original = names | {"_malloc"}
        check_unit(original, original, names)
        for changed in (original - {"_TIFFClose"}, names, original | {"__elfcalls"}):
            with self.assertRaises(ValueError):
                check_unit(original, changed, names)
        with self.assertRaises(ValueError):
            check_unit(original, original, names - {"_TIFFClientOpen"})
