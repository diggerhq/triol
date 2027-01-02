"""Offline controls for the event relink."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.hitoolbox import check_delta, NAMES, PROCESS


class Events(unittest.TestCase):
    def test_menu_isolation(self):
        from link.menu import NATIVE, check_menu
        gl = [("_gl" + str(i), -2, False) for i in range(30)]
        after = [("kept", 1, False), ("other", -2, False)]
        before = gl + [(n, 1, False) for n in NATIVE] + [("_objc_msgSend", -2, False)] + after
        check_menu(before, after)
        for bad in [after + gl[:1], after[1:], after * 2, [("kept", 2, False), after[1]]]:
            with self.assertRaises(ValueError):
                check_menu(before, bad)
        with self.assertRaises(ValueError):
            check_menu(before[1:], after)

    def test_process_bindings(self):
        names = sorted(PROCESS)
        self.assertEqual(len(names), 5)
        before = [(n, -2, False) for n in names]
        after = [(n, 3, False) for n in names]
        check_delta(before, after, PROCESS, 3)
        for bad in [after[:-1], before, after + after[:1],
                    [(names[0], 3, True)] + after[1:],
                    [(names[0], 8, False)] + after[1:]]:
            with self.assertRaises(ValueError):
                check_delta(before, bad, PROCESS, 3)

    def test_exact_change(self):
        names = set(NAMES.read_text().splitlines())
        self.assertEqual(len(names), 19)
        other = [("unrelated", 3, False), ("weak", -2, True)]
        before = [(n, -2, False) for n in sorted(names)] + other
        after = [(n, 8, False) for n in sorted(names)] + other
        check_delta(before, after, names)
        for bad in [after[1:], after + after[:1], after[:-1],
                    [(after[0][0], 8, True)] + after[1:],
                    [(after[0][0], 7, False)] + after[1:],
                    after[:-2] + [("unrelated", 8, False), other[-1]]]:
            with self.assertRaises(ValueError):
                check_delta(before, bad, names)
        with self.assertRaises(ValueError):
            check_delta(after, after, names)


if __name__ == "__main__":
    unittest.main()
