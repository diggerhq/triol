# SPDX-License-Identifier: Apache-2.0
"""Link-only Mach-O controls. No fixture code or data is ever loaded."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from graphics import CF, CG, IDENTITY, SCALAR, demand, verify


class Routes(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.names = demand()
        self.direct = self.names[CF] - IDENTITY
        self.owner = self.names[CG] | IDENTITY

    def image(self, name, names, *deps):
        # Data labels only, to exercise ld64 and the real export trie reader.
        labels = ".data\n" + "".join(
            f'.globl "{n}"\n"{n}": .quad 0\n' for n in sorted(names)
        )
        obj = self.root / "labels.o"
        out = self.root / Path(name).name
        subprocess.run(["llvm-mc", "-triple=arm64-apple-macos27", "-filetype=obj",
                        "-o", obj], input=labels, text=True, check=True)
        subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos",
                        "27", "27", "-dylib", "-install_name", name, obj,
                        *deps, "-o", out], check=True)
        return out

    def test_routes(self):
        cg = self.image(CG, self.owner)
        cf = self.image(CF, self.direct, "-reexport_library", cg)
        verify(self.names, cf, cg)
        cf = self.image(CF, self.direct, cg)
        with self.assertRaisesRegex(ValueError, "CoreFoundation ->"):
            verify(self.names, cf, cg)

    def test_identity_and_coverage(self):
        cg = self.image(CG, self.owner)
        cf = self.image(CF, self.direct | {SCALAR + "N"}, "-reexport_library", cg)
        with self.assertRaisesRegex(ValueError, "duplicate CGFloat"):
            verify(self.names, cf, cg)
        cf = self.image(CF, self.direct, "-reexport_library", cg)
        for missing, error in [(self.names[CG], "direct CoreGraphics"),
                               ({SCALAR + "SeAAMc"}, "reexported CGFloat")]:
            cg = self.image(CG, self.owner - missing)
            with self.assertRaisesRegex(ValueError, error):
                verify(self.names, cf, cg)


if __name__ == "__main__":
    unittest.main()
