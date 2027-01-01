"""A04 fixture tests. Run from fixtures/static: python3 -m unittest -v tests.test_fixtures"""
import hashlib
import json
import os
import shutil
import struct
import subprocess
import tempfile
import unittest

from tests import inspect_tool as I

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def read(path, mode="rb"):
    with open(path, mode) as f:
        return f.read()


V = json.loads(read(os.path.join(HERE, "vectors.json"), "r"))
try:
    from tests import fakekernel as K
except ImportError:                      # unicorn is a test-only dependency
    K = None
NEED_EMU = os.environ.get("A04_REQUIRE_EMU") == "1"


def sha(b):
    return hashlib.sha256(b).hexdigest()


def build(asm, out):
    env = dict(os.environ, ASM=asm, OUT=out)
    subprocess.run([os.path.join(HERE, "build.sh")], check=True, env=env, capture_output=True)
    return {n: read(os.path.join(out, f"{n}.macho")) for n in V["fixtures"]}


class Build(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp()
        cls.gnu = build("gnu", os.path.join(cls.tmp, "gnu"))
        cls.llvm = build("llvm", os.path.join(cls.tmp, "llvm"))

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp)

    def test_sources_match_recorded_digests(self):
        for name, f in V["fixtures"].items():
            self.assertEqual(sha(read(os.path.join(HERE, f["source"]))), f["source_sha256"], name)

    def test_gnu_and_llvm_assemblers_agree_with_vectors(self):
        for name, f in V["fixtures"].items():
            self.assertEqual(sha(self.gnu[name]), f["sha256"], name)
            self.assertEqual(self.gnu[name], self.llvm[name], name)
            self.assertEqual(len(self.gnu[name]), f["size"], name)
            code = self.gnu[name][int(f["pc"], 16) - int(f["segment"]["vmaddr"], 16):]
            self.assertEqual(sha(code), f["code_sha256"], name)

    def test_build_is_repeatable(self):
        again = build("gnu", os.path.join(self.tmp, "again"))
        self.assertEqual(again, self.gnu)


class Inspect(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp()
        cls.images = build("gnu", cls.tmp)

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp)

    def path(self, name):
        return os.path.join(self.tmp, f"{name}.macho")

    def test_fields_match_vectors(self):
        for name, f in V["fixtures"].items():
            r = I.inspect(self.path(name))
            s = f["segment"]
            self.assertEqual(r["pc"], int(f["pc"], 16))
            self.assertEqual(r["vmaddr"], int(s["vmaddr"], 16))
            self.assertEqual(r["vmsize"], int(s["vmsize"], 16))
            self.assertEqual(r["filesize"], int(s["filesize"], 16))
            self.assertEqual(r["segment"]["segname"], s["name"])
            self.assertEqual(sorted(r["selectors"]), sorted(set(f["selectors"])))

    def test_guard_fixture_cannot_write(self):
        self.assertEqual(I.inspect(self.path("guard_fault"))["selectors"], [1])

    def mutate(self, name, patches, truncate=None):
        b = bytearray(self.images[name])
        for off, fmt, val in patches:
            struct.pack_into(fmt, b, off, val)
        if truncate:
            b = b[:truncate]
        p = os.path.join(self.tmp, "mutant.macho")
        with open(p, "wb") as f:
            f.write(b)
        return p

    def test_negative_mutations_are_rejected(self):
        code = 0x190
        sp_in_state = 0x68 + 16 + 31 * 8
        cases = {
            "x86_64 cputype": [(4, "<I", 0x01000007)],
            "arm64e subtype": [(8, "<I", 2)],
            "MH_DYLIB filetype": [(12, "<I", 6)],
            "no MH_NOUNDEFS": [(24, "<I", 0)],
            "interpreter command": [(0x68, "<I", 0xE)],
            "LC_MAIN instead of thread": [(0x68, "<I", 0x80000028)],
            "rwx initprot": [(0x20 + 60, "<I", 7)],
            "rw- maxprot": [(0x20 + 56, "<I", 3)],
            "sp set in thread state": [(sp_in_state, "<Q", 0x1000)],
            "pc inside header": [(sp_in_state + 8, "<Q", 0x1_0000_0020)],
            "svc #0x81": [(code + 0x24 * 0 + 0x20, "<I", 0xD4001021)],
            "brk": [(code + 0x24, "<I", 0xD4200000)],
            "filesize beyond file": [(0x20 + 48, "<Q", 0x300)],
        }
        for label, patches in cases.items():
            with self.subTest(label):
                with self.assertRaises(I.InspectError) as e:
                    I.inspect(self.mutate("guard_fault", patches))
                print(f"\n    rejected {label}: {e.exception}", end="")
        with self.assertRaises(I.InspectError):
            I.inspect(self.mutate("success", [], truncate=600))

    def with_extra_command(self, name, cmd):
        """Well-formed variant with one more load command, code moved after it."""
        old = self.images[name]
        ncmds, sizeofcmds = struct.unpack_from("<II", old, 16)
        end = 32 + sizeofcmds
        code = old[0x190:]
        head = bytearray(old[:end]) + cmd
        head += bytes(-len(head) % 16)
        b = head + code
        struct.pack_into("<II", b, 16, ncmds + 1, sizeofcmds + len(cmd))
        struct.pack_into("<Q", b, 0x20 + 48, len(b))                      # filesize
        struct.pack_into("<Q", b, 0x68 + 16 + 32 * 8, 0x1_0000_0000 + len(head))  # pc
        p = os.path.join(self.tmp, "extra.macho")
        with open(p, "wb") as f:
            f.write(b)
        return p

    def test_well_formed_dynamic_commands_are_rejected(self):
        path = b"/usr/lib/dyld\0\0\0\0\0\0\0"                              # 20 bytes
        dylib = b"/usr/lib/libSystem.B.dylib\0\0\0\0\0\0"                 # 32 bytes
        cases = {
            "LC_LOAD_DYLINKER": struct.pack("<III", 0xE, 12 + len(path), 12) + path,
            "LC_LOAD_DYLIB": struct.pack("<IIIIII", 0xC, 24 + len(dylib), 24, 2, 0x10000, 0x10000) + dylib,
            "LC_MAIN": struct.pack("<IIQQ", 0x80000028, 24, 0x190, 0),
        }
        # Control: an inert well-formed command the profile does not allow either.
        cases["LC_UUID"] = struct.pack("<II", 0x1B, 24) + bytes(16)
        for label, cmd in cases.items():
            with self.subTest(label):
                with self.assertRaises(I.InspectError) as e:
                    I.inspect(self.with_extra_command("guard_fault", cmd))
                self.assertNotIn("rejected the file", str(e.exception))
                print(f"\n    rejected {label}: {e.exception}", end="")

    def test_extra_command_helper_control(self):
        # The helper itself yields a file the tools accept: without this the test above could
        # pass only because the variant is malformed.
        header, cmds, _ = I.load_commands(self.with_extra_command("guard_fault", struct.pack("<II", 0x1B, 24) + bytes(16)))
        self.assertEqual([c["cmd"] for c in cmds], ["LC_SEGMENT_64", "LC_UNIXTHREAD", "LC_UUID"])

    def test_write_injected_into_guard_fixture_is_visible(self):
        # mov x16, #4 in place of mov x16, #1: the inspector must report selector 4.
        p = self.mutate("guard_fault", [(0x190 + 0x1c, "<I", 0xD2800090)])
        self.assertEqual(I.inspect(p)["selectors"], [4])


@unittest.skipIf(K is None and not NEED_EMU, "unicorn not installed (test-only dependency)")
class Emulate(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if K is None:
            raise RuntimeError("A04_REQUIRE_EMU=1 but unicorn is not importable")
        cls.tmp = tempfile.mkdtemp()
        images = build("gnu", cls.tmp)
        cls.fx = {n: (images[n], I.inspect(os.path.join(cls.tmp, f"{n}.macho"))) for n in images}

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp)

    def run_fx(self, name, challenge, **kw):
        img, rep = self.fx[name]
        return K.run(img, rep, challenge, **kw)

    def test_success_for_every_challenge(self):
        for c in V["challenges"]:
            ch = bytes.fromhex(c["hex"])
            for pid in (1, 42, 0x7FFFFFFF):
                o = self.run_fx("success", ch, pid=pid)
                self.assertIsNone(o.error, c["name"])
                self.assertEqual(o.exit_status, 37, c["name"])
                self.assertEqual(o.calls, V["fixtures"]["success"]["selectors"])
                self.assertEqual(o.writes, [(1, ch, 16, False), (1000, b"", None, True)])

    def test_sequence_matches_expected_serial(self):
        for c in V["challenges"]:
            ch = bytes.fromhex(c["hex"])
            seq = [(s["launch"], self.run_fx(s["fixture"], ch)) for s in V["sequence"]]
            self.assertEqual(K.transcript(seq), V["expected_serial"][c["name"]], c["name"])

    def test_guard_fault(self):
        f = V["fixtures"]["guard_fault"]
        for sp in (K.STACK_TOP, K.STACK_TOP - 0x10, K.STACK_TOP - 0x3FF0):
            o = self.run_fx("guard_fault", bytes(16), sp=sp)
            self.assertEqual(o.fault_addr, K.STACK_TOP - 2 * K.PAGE)
            self.assertEqual(o.fault_pc, int(f["fault_pc"], 16))
            self.assertEqual((o.writes, o.calls, o.exit_status), ([], [], None))

    def test_guard_mapped_never_reports_success(self):
        o = self.run_fx("guard_fault", b"tirol-challenge!", faults=K.Faults(map_guard=True))
        self.assertEqual((o.exit_status, o.writes, o.fault_addr), (80, [], None))

    def test_broken_kernels_never_exit_37(self):
        ch = bytes.fromhex(V["challenges"][1]["hex"])
        cases = {"pid_changes": 68, "pid_zero": 66, "short_write": 70, "accept_bad_fd": 71,
                 "wrong_errno": 72, "ignore_carry": 65}
        for flag, code in cases.items():
            with self.subTest(flag):
                o = self.run_fx("success", ch, faults=K.Faults(**{flag: True}))
                self.assertEqual(o.exit_status, code)
                self.assertIn(str(code), V["fixtures"]["success"]["exit_codes"])
        o = self.run_fx("success", ch, faults=K.Faults(x1=15))
        self.assertEqual((o.exit_status, o.writes), (64, []))

    def test_success_does_not_fall_through_after_exit(self):
        img, rep = self.fx["success"]
        # exit that returns: the next instruction is udf, so the fake kernel sees a fault, not code.
        words = [int.from_bytes(img[i:i + 4], "little") for i in range(rep["code_offset"], len(img), 4)]
        self.assertEqual(words[-2:], [0xD4001001, 0x00000000])


if __name__ == "__main__":
    unittest.main()
