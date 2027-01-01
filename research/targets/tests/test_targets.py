"""A03 tests. Synthetic images here are original minimal byte layouts built in-test."""
import hashlib
import json
import os
import struct
import subprocess
import sys
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "tools"))
import machoprobe  # noqa: E402

ARTIFACT_DIR = os.environ.get("A03_ARTIFACT_DIR")


def synth(cputype=0x0100000C, cpusub=0, filetype=2, extra_cmds=b"", ncmds_extra=0, sizeofcmds_delta=0):
    seg = struct.pack("<II16sQQQQIIII", 0x19, 72, b"__PAGEZERO", 0, 1 << 32, 0, 0, 0, 0, 0, 0)
    main = struct.pack("<IIQQ", 0x80000028, 24, 0x4000, 0)
    build = struct.pack("<IIIIII", 0x32, 24, 1, 14 << 16, 14 << 16 | 5 << 8, 0)
    cmds = seg + main + build + extra_cmds
    hdr = struct.pack("<IIIIIIII", 0xFEEDFACF, cputype, cpusub, filetype, 3 + ncmds_extra,
                      len(cmds) + sizeofcmds_delta, 0x200085, 0)
    return hdr + cmds


class Probe(unittest.TestCase):
    def test_positive_synthetic_thin_arm64(self):
        r = machoprobe.probe(synth())
        self.assertEqual(r["cputype"], "arm64")
        self.assertEqual(r["build"]["minos"], "14.0.0")
        self.assertEqual(r["entry"]["kind"], "LC_MAIN")
        self.assertEqual(r["dylibs"], [])

    def rejects(self, data, needle):
        with self.assertRaises(machoprobe.Reject) as cm:
            machoprobe.probe(data)
        self.assertIn(needle, str(cm.exception))

    def test_negative_fat(self):
        self.rejects(struct.pack(">II", 0xCAFEBABE, 2) + b"\0" * 64, "universal")

    def test_negative_x86_64(self):
        self.rejects(synth(cputype=0x01000007), "not arm64")

    def test_negative_arm64e(self):
        self.rejects(synth(cpusub=0x80000002), "arm64e")

    def test_negative_dylib_filetype(self):
        self.rejects(synth(filetype=6), "not MH_EXECUTE")

    def test_negative_sizeofcmds_overrun(self):
        self.rejects(synth(sizeofcmds_delta=4096), "exceed file")

    def test_negative_bad_cmdsize(self):
        bad = struct.pack("<II", 0x1B, 12) + b"\0" * 4
        self.rejects(synth(extra_cmds=bad, ncmds_extra=1), "bad load command size")

    def test_negative_encrypted(self):
        enc = struct.pack("<IIIIII", 0x2C, 24, 0x4000, 0x4000, 1, 0)
        self.rejects(synth(extra_cmds=enc, ncmds_extra=1), "encrypted")

    def test_negative_32bit(self):
        self.rejects(struct.pack("<I", 0xFEEDFACE) + b"\0" * 60, "not a 64-bit")


class Manifest(unittest.TestCase):
    REQUIRED = ["v", "id", "project", "artifact", "license_evidence", "image", "dependencies", "cases",
                "acquisition", "provenance"]

    def manifests(self):
        d = os.path.join(ROOT, "manifests")
        return [json.load(open(os.path.join(d, f))) for f in sorted(os.listdir(d)) if f.endswith(".json")]

    def test_fields(self):
        ms = self.manifests()
        self.assertTrue(ms)
        for m in ms:
            for k in self.REQUIRED:
                self.assertIn(k, m)
            self.assertEqual(m["v"], 0)
            a = m["artifact"]
            self.assertRegex(a["sha256"], r"^[0-9a-f]{64}$")
            self.assertTrue(a["release_url"].startswith("https://"))
            self.assertTrue(m["license_evidence"]["files"])
            self.assertTrue(m["dependencies"]["direct"])
            classes = [c["expected_class"] for c in m["cases"]]
            self.assertIn("success", classes)
            self.assertTrue(any(c != "success" for c in classes), "needs a failing input")
            for c in m["cases"]:
                self.assertNotIn("--version", c["argv"], "version-only success is not evidence")
                bytes.fromhex(c["stdin_hex"])
                if c["expected"] is None:
                    self.assertIn(c["capture"]["status"], ("blocked", "pending"))

    def test_inventory_matches_manifest(self):
        for m in self.manifests():
            inv = json.load(open(os.path.join(ROOT, m["image"]["inventory"])))
            self.assertEqual(inv["sha256"], m["artifact"]["sha256"])
            self.assertEqual(inv["minos"], m["image"]["minos"])
            self.assertEqual([d["path"] for d in inv["dylibs"]], [d["path"] for d in m["dependencies"]["direct"]])
            self.assertEqual(len(inv["imports"]), m["dependencies"]["imports"])

    def test_no_binaries_committed(self):
        for dp, _, fs in os.walk(ROOT):
            for f in fs:
                with open(os.path.join(dp, f), "rb") as fh:
                    head = fh.read(4)
                self.assertNotIn(head, (b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe", b"\x7fELF"), f)

    def test_holdout_sealed_only(self):
        h = json.load(open(os.path.join(ROOT, "holdout", "sealed.json")))
        self.assertEqual(h["v"], 0)
        self.assertRegex(h["sealed_id"], r"^[0-9a-f]{64}$")
        self.assertEqual(sorted(h), ["commitment_scheme", "custodian", "sealed_id", "status", "v"])


class Holdout(unittest.TestCase):
    def opening(self, **kw):
        o = {"v": 0, "project": "example/synthetic", "tag": "t", "asset_url": "https://example.invalid/a",
             "asset_sha256": "00" * 32, "binary_sha256": "11" * 32, "nonce": "ab" * 32}
        o.update(kw)
        return json.dumps(o, sort_keys=True, separators=(",", ":")).encode()

    def test_positive_seal_roundtrip(self):
        import holdout
        b = self.opening()
        self.assertEqual(holdout.seal(b), hashlib.sha256(b"tirol-holdout-v0\0" + b).hexdigest())

    def test_negative_tampered_identity_changes_seal(self):
        import holdout
        self.assertNotEqual(holdout.seal(self.opening()), holdout.seal(self.opening(project="example/other")))

    def test_negative_short_nonce_and_noncanonical(self):
        import holdout
        with self.assertRaises(ValueError):
            holdout.seal(self.opening(nonce="ab"))
        with self.assertRaises(ValueError):
            holdout.seal(b" " + self.opening())


@unittest.skipUnless(ARTIFACT_DIR, "set A03_ARTIFACT_DIR (check.sh does) to run against the real artifact")
class RealArtifact(unittest.TestCase):
    def path(self):
        return os.path.join(ARTIFACT_DIR, "jq-macos-arm64")

    def test_positive_inventory_reproduces(self):
        out = subprocess.run([sys.executable, "-I", os.path.join(ROOT, "tools", "inventory.py"), self.path()],
                             capture_output=True, text=True)
        self.assertEqual(out.returncode, 0, out.stdout + out.stderr)
        committed = open(os.path.join(ROOT, "inventory", "jq-1.8.2-macos-arm64.json")).read()
        self.assertEqual(out.stdout, committed)

    def test_negative_patched_byte_changes_identity(self):
        data = bytearray(open(self.path(), "rb").read())
        data[0x4000] ^= 0xFF
        m = json.load(open(os.path.join(ROOT, "manifests", "jq-1.8.2-macos-arm64.json")))
        self.assertNotEqual(hashlib.sha256(data).hexdigest(), m["artifact"]["sha256"])
        self.assertNotEqual(machoprobe.probe(bytes(data))["sha256"], m["artifact"]["sha256"])

    def test_negative_corrupt_fixup_chain(self):
        data = bytearray(open(self.path(), "rb").read())
        r = machoprobe.probe(bytes(data))
        seg = [s for s in r["segments"] if s["name"] == "__DATA_CONST"][0]
        off = seg["fileoff"]  # first chained pointer (page_start 0) is a bind in __got
        v = struct.unpack_from("<Q", data, off)[0]
        struct.pack_into("<Q", data, off, (v & ~0xFFFFFF) | 0xFFFFFF)
        with self.assertRaises(machoprobe.Reject):
            machoprobe.probe(bytes(data))

    def test_negative_amd64_sibling_rejected(self):
        p = os.path.join(ARTIFACT_DIR, "jq-macos-amd64")
        if not os.path.exists(p):
            self.skipTest("amd64 sibling not fetched")
        with self.assertRaises(machoprobe.Reject):
            machoprobe.probe(open(p, "rb").read())


if __name__ == "__main__":
    unittest.main(verbosity=2)
