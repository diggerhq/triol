"""Offline controls for the QuickDraw host experiment."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.regions import REGIONS, check_regions


class Regions(unittest.TestCase):
    def test_only_region_calls_change(self):
        self.assertEqual(len(REGIONS), 12)
        before = [(n, -2, False) for n in sorted(REGIONS)] + [("other", 1, False)]
        after = [(n, 3, False) for n in sorted(REGIONS)] + before[-1:]
        check_regions(before, after)
        for bad in [after[1:], after + after[:1], after[:-1] + [("other", 3, False)],
                    [(after[0][0], 3, True)] + after[1:],
                    [(after[0][0], 2, False)] + after[1:]]:
            with self.assertRaises(ValueError):
                check_regions(before, bad)
        with self.assertRaises(ValueError):
            check_regions(after, after)


if __name__ == "__main__":
    unittest.main()
