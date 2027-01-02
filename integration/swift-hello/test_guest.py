# SPDX-License-Identifier: Apache-2.0
"""Host-only transcript controls. Never count these as boots."""
import json
from pathlib import Path
import tempfile
import unittest

from guest import HERE, stage, verify


class Adapter(unittest.TestCase):
    def test_external_core(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = (stage(Path(tmp), 9536672) / "src/guest.rs").read_text()
            self.assertIn("const CORE_LEN: usize = 9536672;", source)
            self.assertIn("CORE_PA + CORE_LEN as u64 <= info.free.end", source)
            self.assertNotIn('env!("TIROL_C06_LIBC06")', source)

    def test_c06_slots(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = (stage(Path(tmp)) / "src/guest.rs").read_text()
            self.assertIn('"/usr/lib/swift/libswiftCore.dylib"', source)
            self.assertIn('"/bin/hello"', source)
            self.assertIn('(1, good, &SET_A)', source)
            self.assertNotIn('(2, good, second)', source)


class Transcript(unittest.TestCase):
    vector = json.loads((HERE / "vector.json").read_text())
    lines = [
        "TIROL BOOT", "TIROL READY", "T0 BOOT 14",
        "TIROL DIAG BASELINE frames=0 tables=0", "T0 START 1",
        "T0 DATA 1 1 " + b"Hello, Ti".hex(),
        "T0 DATA 1 1 " + b"rol!\n2 words, 3 boots\n".hex(),
        "T0 EXIT 1 0", "T0 CLEAN 0 0", "T0 END",
    ]
    serial = ("\n".join(lines) + "\n").encode()

    def test_split_write(self):
        self.assertTrue(verify(self.serial, self.vector))

    def test_corruption(self):
        for before, after in [
            (b"BOOT 14", b"BOOT 12"),
            (b"DATA 1 1", b"DATA 1 2"),
            (b"4865", b"4866"),
            (b"EXIT 1 0", b"EXIT 1 37"),
            (b"EXIT", b"UNSUPPORTED 1 bsd_337\nT0 EXIT"),
            (b"CLEAN 0", b"CLEAN 1"),
            (b"T0 END", b""),
            (b"T0 END", b"T0 END\nT0 PANIC extra"),
        ]:
            with self.subTest(after=after):
                self.assertIn(before, self.serial)
                self.assertFalse(verify(self.serial.replace(before, after), self.vector))


if __name__ == "__main__":
    unittest.main()
