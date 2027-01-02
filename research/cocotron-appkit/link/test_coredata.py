"""Offline controls for strict CoreData imports."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.coredata import check_imports


class CoreData(unittest.TestCase):
    def test_coredata_imports(self):
        demand = {"_sqlite3_step", "_malloc"}
        good = [("_sqlite3_step", 4, False), ("_malloc", 5, False)]
        check_imports(good, demand)
        for ordinal, weak in [(4, True), (2, False), (-2, False), (6, False)]:
            with self.assertRaises(ValueError):
                check_imports([("_sqlite3_step", ordinal, weak), good[1]], demand)
        with self.assertRaises(ValueError):
            check_imports(good[:1], demand)


if __name__ == "__main__":
    unittest.main()
