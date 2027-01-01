#!/usr/bin/env python3
"""EC04 host tests: reproducible image, pre-upload refusals, and ami.py against a local fake.

Synthetic inputs (a minimal PE32+ header and a minimal ELF64) keep these tests independent
of the cargo build; check.sh repeats reproducibility with the real AZ02 stub and probe.
"""
import json
import os
import struct
import subprocess
import sys
import tempfile
import unittest
import uuid
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
IMG = HERE.parent
sys.path.insert(0, str(IMG))
import mkimage  # noqa: E402
import ami  # noqa: E402

SECTOR = mkimage.SECTOR


def pe(machine=0xAA64, magic=0x20B, subsystem=10, size=3000):
    b = bytearray(size)
    b[0:2] = b"MZ"
    struct.pack_into("<I", b, 0x3C, 0x40)
    b[0x40:0x44] = b"PE\0\0"
    struct.pack_into("<HH", b, 0x44, machine, 0)
    struct.pack_into("<H", b, 0x58, magic)
    struct.pack_into("<H", b, 0x58 + 68, subsystem)
    b[0x200:] = bytes((i * 7) & 0xFF for i in range(size - 0x200))
    return bytes(b)


def elf(machine=183, etype=2, size=5000, pt=1):
    b = bytearray(size)
    b[0:6] = b"\x7fELF\x02\x01"
    struct.pack_into("<HH", b, 16, etype, machine)
    struct.pack_into("<Q", b, 32, 64)
    struct.pack_into("<HH", b, 54, 56, 1)
    struct.pack_into("<IIQQQQQ", b, 64, pt, 5, 0x1000, 0x40200000, 0x40200000, 100, 100)
    b[0x1000:] = bytes((i * 13) & 0xFF for i in range(size - 0x1000))
    return bytes(b)


STUB, KERNEL = pe(), elf()


def refix_gpt(img: bytearray):
    """Recompute array and header CRCs after an edit to the primary entry array."""
    last = len(img) // SECTOR - 1
    table = bytes(img[2 * SECTOR:2 * SECTOR + 128 * 128])
    bak = last - 32
    img[bak * SECTOR:bak * SECTOR + len(table)] = table
    for lba in (1, last):
        h = img[lba * SECTOR:lba * SECTOR + 92]
        struct.pack_into("<I", h, 88, zlib.crc32(table))
        struct.pack_into("<I", h, 16, 0)
        struct.pack_into("<I", h, 16, zlib.crc32(h))
        img[lba * SECTOR:lba * SECTOR + 92] = h


def find(img, needle):
    i = img.find(needle, mkimage.ESP_FIRST * SECTOR)
    assert i > 0
    return i


class Image(unittest.TestCase):
    def setUp(self):
        self.img = mkimage.build(STUB, KERNEL)

    def refused(self, img, why):
        with self.assertRaises(mkimage.Refused) as cm:
            mkimage.check(bytes(img))
        self.assertIn(why, str(cm.exception))

    def test_reproducible(self):
        self.assertEqual(self.img, mkimage.build(STUB, KERNEL))
        other = mkimage.build(STUB, elf(size=5001))
        self.assertNotEqual(self.img, other)

    def test_check_reads_back_inputs(self):
        r = mkimage.check(self.img)
        self.assertEqual(r["disk_bytes"], 64 << 20)
        self.assertEqual(r["stub"]["bytes"], len(STUB))
        self.assertEqual(r["kernel"]["bytes"], len(KERNEL))
        self.assertGreaterEqual(r["esp"]["clusters"], 65525)

    def test_build_refuses_non_arm64_stub(self):
        for bad, why in ((pe(machine=0x8664), "not arm64"), (pe(magic=0x10B), "not PE32+"),
                         (pe(subsystem=3), "not an EFI application"), (b"not a pe", "no MZ")):
            with self.assertRaises(mkimage.Refused) as cm:
                mkimage.build(bad, KERNEL)
            self.assertIn(why, str(cm.exception))

    def test_build_refuses_bad_kernel(self):
        for bad, why in ((elf(machine=62), "not AArch64"), (elf(etype=3), "not ET_EXEC"),
                         (elf(pt=0), "no PT_LOAD"), (b"\x7fELF\x01\x01" + bytes(60), "ELF64")):
            with self.assertRaises(mkimage.Refused) as cm:
                mkimage.build(STUB, bad)
            self.assertIn(why, str(cm.exception))

    def test_check_refuses_stub_patched_to_x86(self):
        img = bytearray(self.img)
        i = find(img, STUB[:0x48])
        struct.pack_into("<H", img, i + 0x44, 0x8664)
        self.refused(img, "not arm64")

    def test_check_refuses_no_esp_type(self):
        img = bytearray(self.img)
        img[2 * SECTOR:2 * SECTOR + 16] = uuid.UUID("ebd0a0a2-b9e5-4433-87c0-68b6b72699c7").bytes_le
        refix_gpt(img)
        self.refused(img, "0 EFI System Partitions")

    def test_check_refuses_missing_stub(self):
        img = bytearray(self.img)
        i = find(img, b"BOOTAA64EFI")
        img[i:i + 11] = b"BOOTX64 EFI"
        self.refused(img, "BOOTAA64.EFI not found")

    def test_check_refuses_gpt_damage(self):
        img = bytearray(self.img)
        img[2 * SECTOR + 40] ^= 1          # partition array, CRC not fixed
        self.refused(img, "CRC mismatch")
        img = bytearray(self.img)
        img[-SECTOR:] = bytes(SECTOR)      # backup header gone
        self.refused(img, "no header")
        img = bytearray(self.img)
        img[450] = 0x07
        self.refused(img, "protective MBR")
        self.refused(self.img[:-SECTOR], "whole number of MiB")

    def test_check_refuses_fat_damage(self):
        img = bytearray(self.img)
        esp = mkimage.ESP_FIRST * SECTOR
        img[esp:esp + SECTOR] = bytes(SECTOR)
        self.refused(img, "no FAT boot sector")
        img = bytearray(self.img)
        fat1 = esp + mkimage.RESERVED * SECTOR
        img[fat1 + 4 * 10] ^= 1
        self.refused(img, "FAT copies differ")
        # Point KERNEL.ELF's first cluster at the stub's chain on both FATs: cross-link.
        img = bytearray(self.img)
        s = find(img, b"BOOTAA64EFI")
        k = find(img, b"KERNEL  ELF")
        img[k + 20:k + 22], img[k + 26:k + 28] = img[s + 20:s + 22], img[s + 26:s + 28]
        self.refused(img, "cross-linked")

    def test_manifest_binding(self):
        r = mkimage.check(self.img)
        mkimage.check(self.img, r)
        with self.assertRaises(mkimage.Refused):
            mkimage.check(self.img, dict(r, sha256="0" * 64))

    def test_cli_refused_writes_nothing(self):
        with tempfile.TemporaryDirectory() as d:
            d = Path(d)
            (d / "s.efi").write_bytes(pe(machine=0x8664))
            (d / "k.elf").write_bytes(KERNEL)
            p = subprocess.run([sys.executable, "-I", str(IMG / "mkimage.py"), "build", "--stub",
                                str(d / "s.efi"), "--kernel", str(d / "k.elf"), "--out",
                                str(d / "disk.raw")], capture_output=True, text=True)
            self.assertEqual(p.returncode, 2)
            self.assertIn("REFUSED", p.stderr)
            self.assertEqual(sorted(x.name for x in d.iterdir()), ["k.elf", "s.efi"])


class Ami(unittest.TestCase):
    """ami.py against test/fake_aws.py. Proves call sequence and clean-up, not AWS."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        d = self.d = Path(self.tmp.name)
        (d / "bin").mkdir()
        (d / "bin" / "aws").write_text(f"#!/bin/sh\nexec {sys.executable} -I {HERE / 'fake_aws.py'} \"$@\"\n")
        (d / "bin" / "aws").chmod(0o755)
        img = mkimage.build(STUB, KERNEL)
        (d / "disk.raw").write_bytes(img)
        (d / "image.json").write_text(json.dumps(mkimage.check(img)))
        self.env = {k: v for k, v in os.environ.items()
                    if not k.startswith("AWS_") and k not in ("CI", "GITHUB_ACTIONS")}
        self.env.update({
            "PATH": f"{d / 'bin'}:{os.environ['PATH']}",
            "AWS_DEV_ACCESS_KEY_ID": "AKIAFAKEFAKEFAKE0000",
            "AWS_DEV_SECRET_ACCESS_KEY": "fake-secret-value-never-printed",
            "AWS_PROFILE": "should-be-dropped",
            "FAKE_AWS_EXPECT_KEY": "AKIAFAKEFAKEFAKE0000",
            "FAKE_AWS_STATE": str(d / "aws.json"), "FAKE_AWS_LOG": str(d / "calls.log"),
        })

    def tearDown(self):
        self.tmp.cleanup()

    def run_ami(self, *args, fail=None, env=None):
        e = dict(self.env, **(env or {}))
        if fail:
            e["FAKE_AWS_FAIL"] = fail
        code = ("import sys, ami; ami.IMPORT_POLL_S = 0; "
                "sys.exit(ami.main(sys.argv[1:], sleep=lambda s: None))")
        p = subprocess.run([sys.executable, "-c", code, *args], cwd=IMG, env=e,
                           capture_output=True, text=True)
        self.assertNotIn("fake-secret-value", p.stdout + p.stderr)
        self.assertNotIn("AKIAFAKE", p.stdout + p.stderr)
        return p

    def calls(self):
        f = self.d / "calls.log"
        return [json.loads(x) for x in f.read_text().splitlines()] if f.exists() else []

    def aws_state(self):
        return json.loads((self.d / "aws.json").read_text())

    def create(self, **kw):
        return self.run_ami("--live", "create", "--image", str(self.d / "disk.raw"), "--manifest",
                            str(self.d / "image.json"), "--bucket", "tirol-test",
                            "--state", str(self.d / "state.json"), **kw)

    def test_create_then_delete_leaves_nothing(self):
        p = self.create()
        self.assertEqual(p.returncode, 0, p.stderr)
        st, aws = json.loads((self.d / "state.json").read_text()), self.aws_state()
        img = aws["images"][st["ami"]]
        self.assertEqual((img["arch"], img["boot"], img["tirol"]), ("arm64", "uefi", True))
        self.assertTrue(aws["snapshots"][st["snapshot"]]["tirol"])
        self.assertTrue(aws["objects"][st["key"]]["tirol"])
        self.assertTrue(st["key"].startswith(ami.PREFIX))
        p = self.run_ami("--live", "delete", "--state", str(self.d / "state.json"))
        self.assertEqual(p.returncode, 0, p.stderr)
        aws = self.aws_state()
        self.assertEqual((aws["images"], aws["snapshots"], aws["objects"]), ({}, {}, {}))
        p = self.run_ami("--live", "verify-clean", "--bucket", "tirol-test")
        self.assertEqual((p.returncode, p.stdout.splitlines()[-1]), (0, "clean"))

    def test_failed_register_rolls_back(self):
        p = self.create(fail="ec2 register-image")
        self.assertEqual(p.returncode, 1)
        self.assertIn("InjectedFault", p.stderr)
        aws = self.aws_state()
        self.assertEqual((aws["images"], aws["snapshots"], aws["objects"]), ({}, {}, {}))
        ops = [c[c.index("--output") + 2:][:2] for c in self.calls()]
        self.assertIn(["ec2", "delete-snapshot"], ops)
        self.assertIn(["s3api", "delete-object"], ops)
        self.assertEqual(ops[-4:], [["ec2", "describe-images"], ["ec2", "describe-snapshots"],
                                    ["ec2", "describe-import-snapshot-tasks"],
                                    ["s3api", "list-objects-v2"]])

    def test_verify_clean_reports_leftovers(self):
        self.assertEqual(self.create().returncode, 0)
        p = self.run_ami("--live", "verify-clean", "--bucket", "tirol-test")
        self.assertEqual(p.returncode, 1)
        st = json.loads((self.d / "state.json").read_text())
        for r in (st["ami"], st["snapshot"], st["key"]):
            self.assertIn(r, p.stdout)
        # A second create with live resources in the state file is refused.
        p = self.create()
        self.assertEqual(p.returncode, 1)
        self.assertIn("holds live resources", p.stderr)

    def test_bad_image_refused_before_any_call(self):
        img = bytearray((self.d / "disk.raw").read_bytes())
        i = find(img, STUB[:0x48])
        struct.pack_into("<H", img, i + 0x44, 0x8664)
        (self.d / "disk.raw").write_bytes(bytes(img))
        p = self.create()
        self.assertEqual(p.returncode, 2)
        self.assertIn("REFUSED (nothing uploaded)", p.stderr)
        self.assertEqual(self.calls(), [])

    def test_manifest_mismatch_refused_before_any_call(self):
        m = json.loads((self.d / "image.json").read_text())
        (self.d / "image.json").write_text(json.dumps(dict(m, sha256="1" * 64)))
        self.assertEqual(self.create().returncode, 2)
        self.assertEqual(self.calls(), [])

    def test_dry_run_executes_nothing(self):
        p = self.run_ami("create", "--image", str(self.d / "disk.raw"), "--manifest",
                         str(self.d / "image.json"), "--bucket", "tirol-test")
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertEqual(self.calls(), [])
        self.assertIn("--boot-mode uefi", p.stdout)
        self.assertIn("--architecture arm64", p.stdout)
        self.assertIn("Key=tirol,Value=EC04", p.stdout)

    def test_refuses_under_ci_and_without_credentials(self):
        p = self.run_ami("--live", "verify-clean", "--bucket", "b", env={"CI": "true"})
        self.assertEqual(p.returncode, 1)
        self.assertIn("under CI", p.stderr)
        env = dict(self.env)
        del env["AWS_DEV_SECRET_ACCESS_KEY"]
        self.env = env
        p = self.run_ami("--live", "verify-clean", "--bucket", "b")
        self.assertIn("missing AWS_DEV_SECRET_ACCESS_KEY", p.stderr)
        self.assertEqual(self.calls(), [])


if __name__ == "__main__":
    unittest.main()
