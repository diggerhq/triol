"""Offline controls for the Onyx2D decoder probe."""
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.gif import GIF, NAMES, WEAK, check_onyx, unpack


class GifBindings(unittest.TestCase):
    def test_consumer(self):
        info = {"dylibs": [{"kind": "load", "name": GIF}]}
        demand = NAMES | {WEAK}
        binds = [(n, 1, False) for n in sorted(NAMES)] + [(WEAK, -2, True)]
        check_onyx(info, binds, demand)
        for ordinal, weak in ((-2, False), (2, False), (1, True)):
            with self.assertRaises(ValueError):
                check_onyx(info, [(binds[0][0], ordinal, weak), *binds[1:]], demand)
        with self.assertRaises(ValueError):
            check_onyx(info, binds[1:], demand - {binds[0][0]})
        with self.assertRaises(ValueError):
            check_onyx(info, binds[:-1] + [(WEAK, -2, False)], demand)

    def test_unpinned_input_rejected_before_unpack(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            archive = folder/"unexpected.tar.gz"
            archive.write_bytes(b"unexpected")
            with self.assertRaises(ValueError):
                unpack(archive, folder)
            self.assertEqual(list(folder.iterdir()), [archive])
