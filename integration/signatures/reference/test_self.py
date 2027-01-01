"""Synthetic tests only. No Darwin syscalls or signing tools are used."""

import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from mac import check_profile, facts

# Link the real reporting code with an explicitly renamed test double.
MOCK = r"""
#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <unistd.h>

int mock_csops(pid_t pid, unsigned op, void *dst, size_t n) {
    static unsigned index = 0;
    const unsigned ops[] = {0,7,7,16,16};
    const size_t sizes[] = {4,8,4096,8,4096};
    if (pid != getpid() || index >= 5 || ops[index] != op ||
        sizes[index] != n || errno != 0) abort();
    unsigned char *p = dst;
    for (size_t i = 0; i < n; ++i) if (p[i] != 0xa5) abort();
    switch (index++) {
        case 0: {
            if (getenv("TEST_FAILURE")) { errno = 22; return -1; }
            uint32_t flags = 0x12345678;
            memcpy(p, &flags, 4);
            return 0;
        }
        case 1: return 0;
        case 2: p[0]=0; p[7]=1; p[n-1]=2; errno=34; return -1;
        case 3: memset(p,0,n); return 0;
        default: errno=2; return -1;
    }
}
"""


def image(flags=2, extra=None):
    cd = struct.pack(">4I", 0xFADE0C02, 44, 0x20400, flags) + bytes(28)
    entries = [(0, cd)]
    if extra is not None:
        entries.append((extra[0], struct.pack(">II", extra[1], 8)))
    body = b""
    index = b""
    for slot, blob in entries:
        index += struct.pack(">II", slot, 12 + 8 * len(entries) + len(body))
        body += blob
    sig = (
        struct.pack(">III", 0xFADE0CC0, 12 + len(index) + len(body), len(entries))
        + index
        + body
    )
    return (
        struct.pack(
            "<12I", 0xFEEDFACF, 0x100000C, 0, 2, 1, 16, 0, 0, 29, 16, 48, len(sig)
        )
        + sig
    )


class Synthetic(unittest.TestCase):
    def test_profile(self):
        check_profile(image())
        for bad in (
            image(0),
            image(0x20002),
            image(0x10002),
            image()[:-1],
            image(extra=(5, 0xFADE7171)),
            image(extra=(7, 0xFADE7172)),
            image(extra=(5, 1)),
            image(extra=(4, 0xFADE7172)),
            image(extra=(0, 1)),
        ):
            with self.assertRaises(ValueError):
                check_profile(bad)

    def test_report(self):
        with tempfile.TemporaryDirectory() as root:
            mock = Path(root) / "mock.c"
            mock.write_text(MOCK)
            exe = Path(root) / "synthetic"
            subprocess.run(
                [
                    "cc",
                    "-std=c11",
                    "-Wall",
                    "-Wextra",
                    "-Werror",
                    "-Dcsops=mock_csops",
                    HERE / "self.c",
                    mock,
                    "-o",
                    exe,
                ],
                check=True,
            )
            for failure in (False, True):
                out = subprocess.check_output(
                    [exe], env={"TEST_FAILURE": "1"} if failure else {}, text=True
                )
                rows = facts(out)
                with self.assertRaises(ValueError):
                    facts(out.replace('"op":7', '"raw":"unexpected","op":7'))
                with self.assertRaises(ValueError):
                    facts(out.replace('"op":16', '"op":99'))
                self.assertEqual(len(rows), 5)
                status = (-1, 22, 0, 0, 0) if failure else (0, 0, 4, 0, 15)
                expected = [
                    status,
                    (0, 0, 0, 0, 0),
                    (-1, 34, 3, 1, 129),
                    (0, 0, 8, 8, 255),
                    (-1, 2, 0, 0, 0),
                ]
                for row, (rc, errno, changed, zero, mask), (op, size) in zip(
                    rows, expected, [(0, 4), (7, 8), (7, 4096), (16, 8), (16, 4096)]
                ):
                    want = {
                        "op": op,
                        "size": size,
                        "rc": rc,
                        "errno": errno,
                        "changed": changed,
                        "zero": zero,
                        "head_mask": mask,
                    }
                    if op == 0 and not failure:
                        want["flags"] = "12345678"
                    self.assertEqual(row, want)

    def test_guard(self):
        # An extra argument must never select an external target.
        result = subprocess.run(
            [sys.executable, "-I", HERE / "mac.py", "unexpected"],
            check=False,
            capture_output=True,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stdout, b"")
        self.assertIn(b"without arguments", result.stderr)


if __name__ == "__main__":
    unittest.main()
