"""Offline controls for the combined AppKit diagnostic."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import COLLECTION, KEYS, LAYOUT, UI, check_client
from link.onyx import verify
from link.coredata import check_imports


class AppKit(unittest.TestCase):
    def test_coredata_imports(self):
        demand = {"_sqlite3_step", "_malloc"}
        good = [("_sqlite3_step", 4, False), ("_malloc", 5, False)]
        check_imports(good, demand)
        for ordinal, weak in [(4, True), (2, False), (-2, False), (6, False)]:
            with self.assertRaises(ValueError):
                check_imports([("_sqlite3_step", ordinal, weak), good[1]], demand)
        with self.assertRaises(ValueError):
            check_imports(good[:1], demand)

    def test_reexport_and_ordinal(self):
        info = {"dylibs": [{"name": UI, "kind": "reexport"}, {"name": LAYOUT, "kind": "load"}]}
        binds = [("key", 1, False), ("other", -2, True)]
        providers = [(UI, {"key"}, 1), (LAYOUT, set(), 0)]

        def check(rows):
            verify(info, rows, {"key", "other"}, providers, weak_flat={"other"}, reexports={UI})

        check(binds)
        with self.assertRaises(ValueError):
            check([("key", 2, False), binds[1]])
        info["dylibs"][0]["kind"] = "load"
        with self.assertRaises(ValueError):
            check(binds)

    def test_client_names(self):
        direct = {f"direct{i}" for i in range(84)}
        required = direct | KEYS
        weak = {f"weak{i}" for i in range(6)}
        direct.update({"_NSApplicationMain", "_NSBeep"})
        providers = {UI: KEYS, LAYOUT: set(), COLLECTION: set()}
        check_client(required, weak, direct, providers)
        for name in ("_NSApplicationMain", "_NSBeep", "direct0"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                check_client(required, weak, direct - {name}, providers)
        with self.assertRaises(ValueError):
            check_client(required, weak, direct, {**providers, UI: set()})
        with self.assertRaises(ValueError):
            check_client(required, weak, direct, {**providers, LAYOUT: {"weak0"}})


if __name__ == "__main__":
    unittest.main()
