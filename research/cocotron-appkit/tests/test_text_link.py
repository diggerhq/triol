"""Offline controls for the strict text library link."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link import strict


class Bindings(unittest.TestCase):
    def test_dependencies(self):
        image = {"dylibs": [{"name": strict.CF, "kind": "load"}]}
        counts = {strict.CF: 1}
        good = [(strict.STRING, 1, False)]
        strict.check_bindings(image, good, counts)
        for ordinal, weak in ((-2, False), (0, False), (2, False), (1, True)):
            with self.subTest(ordinal=ordinal, weak=weak), self.assertRaises(ValueError):
                strict.check_bindings(image, [(strict.STRING, ordinal, weak)], counts)
        with self.assertRaises(ValueError):
            strict.check_bindings(image, [], counts)
        image["dylibs"][0]["kind"] = "weak"
        with self.assertRaises(ValueError):
            strict.check_bindings(image, good, counts)
