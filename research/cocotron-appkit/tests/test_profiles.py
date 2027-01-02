"""Offline checks for the profile subset and its Onyx2D consumer."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.profiles import COLOR, NAMES, WEAK, check_onyx, constants


class Profiles(unittest.TestCase):
    def test_data_only(self):
        line = 'CFStringRef Example = CFSTR("Example");\n'
        unit = constants(line + 'void other(void) {}\n' + line.rstrip() + ' int extra;\n')
        self.assertEqual(unit, '#include <ColorSync/ColorSync.h>\n' + line)

    def test_bindings(self):
        image = {"dylibs": [{"name": COLOR, "kind": "load"}]}
        demand = NAMES | {WEAK}
        good = [(name, 1, False) for name in NAMES] + [(WEAK, -2, True)]
        check_onyx(image, good, demand)
        for row in [(good[0][0], -2, False), (good[0][0], 1, True)]:
            with self.assertRaises(ValueError):
                check_onyx(image, [row, *good[1:]], demand)
        with self.assertRaises(ValueError):
            check_onyx(image, good[:-1] + [(WEAK, -2, False)], demand)
        with self.assertRaises(ValueError):
            check_onyx(image, good[1:], demand - {good[0][0]})
