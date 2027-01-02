"""Offline controls for the Onyx2D native JPEG conversion."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.jpeg import DEC, ELF, ENC, check_unit, direct_frees


class JPEG(unittest.TestCase):
    def test_encoder(self):
        native = {"_jpeg_finish_compress", "_free"}
        original = native | {ELF}
        check_unit(ENC, original, native)
        for bad in (set(), original, native - {"_free"}, native - {"_jpeg_finish_compress"}):
            with self.assertRaises(ValueError):
                check_unit(ENC, original, bad)
        with self.assertRaises(ValueError):
            check_unit(ENC, native, native)

    def test_decoder(self):
        decoder = {"_jpeg_mem_src", "_jpeg_read_header"}
        check_unit(DEC, decoder, decoder)
        with self.assertRaises(ValueError):
            check_unit(DEC, decoder, decoder | {ELF})

    def test_free_calls(self):
        self.assertEqual(direct_frees(["BR26 False _free", "GOTLDP False _free",
                                      "BR26 False _free_extra", ""]), 1)
