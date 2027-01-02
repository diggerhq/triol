import json
import shutil
import tempfile
import unittest
from pathlib import Path

import harness as h


def rows(path):
    return [json.loads(row) for row in path.read_text().splitlines()]


class Sessions(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        cls.root = Path(tmp.name)
        cls.ref = cls.root / "ref.cast"
        cls.actual = cls.root / "actual.cast"
        for path in (cls.ref, cls.actual):
            h.session(path, "bash", None)

    def variant(self, name, data):
        path = self.root / name
        path.write_text("".join(json.dumps(row) + "\n" for row in data))
        return path

    def test_bash(self):
        h.compare(self.ref, self.actual)
        groups = h.read_cast(self.ref)[2]
        for i, text in [(1, b"alpha\nbeta\n"), (2, b"keep-first\nkeep-last\n"),
                        (4, b"Stopped"), (5, b"sleep 30 &"), (6, b"fg\nsleep 30"),
                        (7, b"^C"), (9, b"echo $?\n1\n")]:
            self.assertIn(text, groups[i])

    @unittest.skipUnless(shutil.which("zsh"), "optional zsh")
    def test_zsh(self):
        a, b = self.root / "z1", self.root / "z2"
        for path in (a, b):
            h.session(path, "zsh", None)
        h.compare(a, b)
        self.assertIn(b"\n1\n", h.read_cast(a)[2][-1])

    def test_timing_only(self):
        data = rows(self.actual)
        for event in data[1:]:
            event[0] += 1
        h.compare(self.ref, self.variant("later", data))

    def test_bytes(self):
        # Rechunk by input boundary so the mutations never depend on PTY reads.
        head, *events = rows(self.actual)
        merged = [head]
        for event in events:
            if event[1] == "o" and len(merged) > 1 and merged[-1][1] == "o":
                merged[-1][2] += event[2]
            else:
                merged.append(event)
        for name, replacement in [("lf", "keep-last\n"), ("lost", ""),
                                  ("changed", "keep-lost\r\n"), ("cr", "keep-last\r")]:
            data = [head] + [[ts, channel, text.replace("keep-last\r\n", replacement)]
                             for ts, channel, text in merged[1:]]
            path = self.variant(name, data)
            if name == "lf":
                h.compare(self.ref, path)
            else:
                with self.assertRaisesRegex(ValueError, "step 2 byte") as caught:
                    h.compare(self.ref, path)
                print(name, caught.exception)

    def test_stale(self):
        ledger = self.root / "seen"
        h.admit(self.actual, ledger)
        with self.assertRaisesRegex(ValueError, "stale challenge"):
            h.admit(self.variant("copy", rows(self.actual)), ledger)
        with self.assertRaisesRegex(ValueError, "stale challenge"):
            h.compare(self.actual, self.actual)

    def test_serial_envelope(self):
        data = rows(self.actual)
        meta = data[0]["i05"]
        meta["kind"] = "serial"
        data.insert(1, [0, "o", meta["challenge"] + "\n"])
        h.compare(self.ref, self.variant("serial", data))
        data[1][2] = rows(self.ref)[0]["i05"]["challenge"] + "\n"
        with self.assertRaisesRegex(ValueError, "stale guest"):
            h.read_cast(self.variant("old", data))

    def test_real_boot_record(self):
        path = h.HERE / "evidence/boot.cast"
        record = json.loads(path.with_suffix(".cast.json").read_text())
        result, problems = h.t0.replay(record)
        self.assertEqual((result["class"], problems), ("pass", []))
        data = rows(path)
        self.assertEqual(data[1:], [[ts, "o", bytes.fromhex(payload).decode()]
                                    for ch, ts, payload in record["events"] if ch == "serial"])
        self.assertEqual(h.read_cast(path)[:2], ("boot", record["challenge"]))
        # Fresh metadata on recycled serial must still fail A08.
        data[0]["i05"].update(seed=rows(self.ref)[0]["i05"]["seed"],
                              challenge=rows(self.ref)[0]["i05"]["challenge"])
        with self.assertRaisesRegex(ValueError, "wrong_challenge"):
            h.read_cast(self.variant("relabelled", data))


if __name__ == "__main__":
    unittest.main(verbosity=2)
