"""Reject partial or misattributed Apple Event links."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.apple_events import CARBON, EVENTS, LAUNCH_EVENTS, RESOURCES, check_delta


class AppleEvents(unittest.TestCase):
    def test_launch_events(self):
        self.assertEqual((len(EVENTS), len(LAUNCH_EVENTS)), (21, 12))
        self.assertFalse(LAUNCH_EVENTS - EVENTS)
        old = [(n, -2, False) for n in LAUNCH_EVENTS]
        new = [(n, 2, False) for n in LAUNCH_EVENTS]
        check_delta(old, new, 1, (0, 12))
        with self.assertRaises(ValueError):
            check_delta(old, new[1:], 1, (0, 12))

    def test_menu_calls(self):
        old = [("_GetResource", -2, False), ("_UCKeyTranslate", -2, False)]
        new = [(n, 3, False) for n, _, _ in old]
        check_delta(old, new, 3, (2, 0), CARBON | RESOURCES)
        check_delta(old, old, 3, (0, 0))
        for bad in (new[:1], [new[0], old[1]], [("_GetResource", 4, False), new[1]],
                    [new[0], ("_UCKeyTranslate", 3, True)]):
            with self.assertRaises(ValueError):
                check_delta(old, bad, 3, (2, 0), CARBON | RESOURCES)

    def test_bindings(self):
        old = [("_GetHandleSize", -2, False), ("_AEDisposeDesc", -2, False),
               ("_Other", 1, False), ("_Optional", -2, True)]
        new = [("_GetHandleSize", 3, False), ("_AEDisposeDesc", 4, False), *old[2:]]
        check_delta(old, new, 3, (1, 1))
        for bad in (new[:1] + new[2:], new + new[:1], new[:-1],
                    [new[0], ("_AEDisposeDesc", 3, False), *new[2:]],
                    [new[0], ("_AEDisposeDesc", 4, True), *new[2:]]):
            with self.assertRaises(ValueError):
                check_delta(old, bad, 3, (1, 1))
        with self.assertRaises(ValueError):
            check_delta(old, new, 3, (1, 2))


if __name__ == "__main__":
    unittest.main()
