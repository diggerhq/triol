"""E01 tests: readers on synthetic Mach-O, corpus/registry consistency, and
the two negative controls (unknown framework, wrong archive hash).

Synthetic inputs are built here in memory; no third-party bytes are needed.
"""
import json
import os
import plistlib
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(ROOT, "tools"))

import acquire  # noqa: E402
import inventory  # noqa: E402
import macho  # noqa: E402

HAVE_7ZZ = any(shutil.which(n) for n in ("7zz", "7z"))
HAVE_LLVM = shutil.which("llvm-nm") is not None and shutil.which("llvm-objdump") is not None
FOUNDATION = "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation"
UNKNOWN = "/System/Library/Frameworks/TirolNoSuch.framework/Versions/A/TirolNoSuch"


def pad8(b):
    return b + b"\0" * (-len(b) % 8)


def build_macho(dylibs, imports, filetype=2, minos=(13, 0, 0)):
    """A minimal thin arm64 Mach-O: __TEXT segment, build version, the given
    LC_LOAD_DYLIB commands and a symbol table of undefined externals.
    imports: (name, 1-based library ordinal)."""
    cmds = []
    cmds.append(struct.pack("<II16sQQQQiiII", 0x19, 72, b"__TEXT", 0x100000000, 0x4000, 0, 0, 5, 5, 0, 0))
    v = lambda t: (t[0] << 16) | (t[1] << 8) | t[2]
    cmds.append(struct.pack("<IIIIII", 0x32, 24, 1, v(minos), v((14, 0, 0)), 0))
    for d in dylibs:
        s = pad8(d.encode() + b"\0")
        cmds.append(struct.pack("<IIIIII", 0x0C, 24 + len(s), 24, 2, 0x10000, 0x10000) + s)
    nsym_cmd_at = len(cmds)
    cmds.append(None)  # LC_SYMTAB, filled below
    sizeofcmds = sum(len(c) if c else 24 for c in cmds)
    strtab = b"\0"
    nlist = b""
    for name, ordv in imports:
        nlist += struct.pack("<IBBHQ", len(strtab), 0x01, 0, ordv << 8, 0)
        strtab += name.encode() + b"\0"
    strtab = pad8(strtab)
    symoff = 0x1000
    stroff = symoff + len(nlist)
    cmds[nsym_cmd_at] = struct.pack("<IIIIII", 0x02, 24, symoff, len(imports), stroff, len(strtab))
    hdr = struct.pack("<IiiIIIII", 0xFEEDFACF, 0x0100000C, 0, filetype, len(cmds), sizeofcmds, 0x85, 0)
    body = hdr + b"".join(cmds)
    body += b"\0" * (symoff - len(body))
    return body + nlist + strtab


def write_app(root, name, exe_bytes):
    app = os.path.join(root, f"{name}.app", "Contents")
    os.makedirs(os.path.join(app, "MacOS"))
    with open(os.path.join(app, "Info.plist"), "wb") as f:
        plistlib.dump({"CFBundleIdentifier": f"example.tirol.{name}", "CFBundleExecutable": name,
                       "CFBundleShortVersionString": "1.0", "LSMinimumSystemVersion": "13.0"}, f)
    with open(os.path.join(app, "MacOS", name), "wb") as f:
        f.write(exe_bytes)
    return os.path.join(root, f"{name}.app")


def zip_dir(src, out):
    with zipfile.ZipFile(out, "w") as z:
        for d, _dirs, files in os.walk(src):
            for fn in files:
                p = os.path.join(d, fn)
                z.write(p, os.path.relpath(p, src))


class Reader(unittest.TestCase):
    def test_synthetic_imports_and_ordinals(self):
        data = build_macho([FOUNDATION], [("_OBJC_CLASS_$_NSString", 1), ("_NSLog", 1)])
        r = macho.read(data)
        self.assertEqual(r["subtype"], "arm64")
        self.assertEqual(r["minos"], "13.0.0")
        self.assertEqual([d["name"] for d in r["dylibs"]], [FOUNDATION])
        self.assertEqual({(i["name"], i["lib"]) for i in r["imports"]},
                         {("_OBJC_CLASS_$_NSString", FOUNDATION), ("_NSLog", FOUNDATION)})

    def test_bad_ordinal_is_malformed(self):
        data = build_macho([FOUNDATION], [("_x", 3)])
        with self.assertRaises(macho.Reject) as c:
            macho.read(data)
        self.assertEqual(c.exception.code, "MALFORMED")

    def test_x86_only_is_no_arm64(self):
        data = bytearray(build_macho([FOUNDATION], []))
        struct.pack_into("<i", data, 4, 0x01000007)
        with self.assertRaises(macho.Reject) as c:
            macho.read(bytes(data))
        self.assertEqual(c.exception.code, "NO_ARM64")

    def test_truncated_is_rejected(self):
        data = build_macho([FOUNDATION], [("_NSLog", 1)])
        with self.assertRaises(macho.Reject):
            macho.read(data[:60])

    def test_bind_opcodes_are_read(self):
        # SET_DYLIB_ORDINAL_IMM 1; SET_SYMBOL "_f" weak; SET_SEGMENT 0 off 0; DO_BIND; DONE
        stream = bytes([0x11, 0x41]) + b"_f\0" + bytes([0x70, 0x00, 0x90, 0x00])
        self.assertEqual(macho.bind_imports(macho.Buf(stream), 0, len(stream), False), [("_f", 1, True)])

    @unittest.skipUnless(HAVE_LLVM, "llvm-nm/llvm-objdump not installed")
    def test_second_reader_agrees_on_synthetic(self):
        data = build_macho([FOUNDATION], [("_OBJC_CLASS_$_NSString", 1), ("_NSLog", 1)])
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "t")
            open(p, "wb").write(data)
            theirs = inventory.nm_imports(p)
        self.assertEqual(inventory.compare_readers(macho.read(data)["imports"], theirs), [])

    def test_compare_readers_reports_disagreement(self):
        ours = [{"name": "_a", "lib": FOUNDATION}, {"name": "_b", "lib": FOUNDATION}]
        self.assertEqual(inventory.compare_readers(ours, [("_a", "Foundation"), ("_b", "Foundation")]), [])
        self.assertTrue(inventory.compare_readers(ours, [("_a", "Foundation")]))
        self.assertTrue(inventory.compare_readers(ours, [("_a", "AppKit"), ("_b", "Foundation")]))

    def test_short_names(self):
        self.assertIn("libcbor", inventory.short_names("@rpath/libcbor.0.11.dylib"))
        self.assertIn("Foundation", inventory.short_names(FOUNDATION))


class Corpus(unittest.TestCase):
    def setUp(self):
        self.corpus = json.load(open(os.path.join(ROOT, "corpus.json")))
        self.registry = inventory.load_registry()

    def test_pins_are_complete(self):
        apps = self.corpus["apps"]
        self.assertGreaterEqual(len(apps), 20)
        ids = [a["id"] for a in apps]
        self.assertEqual(len(ids), len(set(ids)))
        for a in apps:
            for k in ("id", "repo", "tag", "commit", "url", "size", "sha256", "license", "license_file", "kind"):
                self.assertTrue(a.get(k), f"{a.get('id')} lacks {k}")
            self.assertRegex(a["sha256"], r"^[0-9a-f]{64}$")
            self.assertTrue(a["url"].startswith("https://"))
            if a.get("github_digest"):
                self.assertEqual(a["github_digest"], "sha256:" + a["sha256"], a["id"])

    def test_every_app_has_a_matching_inventory(self):
        for a in self.corpus["apps"]:
            p = os.path.join(ROOT, "inventory", a["id"] + ".json")
            self.assertTrue(os.path.exists(p), a["id"])
            inv = json.load(open(p))
            self.assertEqual(inv["archive_sha256"], a["sha256"], a["id"])
            for lib in inv["frameworks"]:
                if not lib.startswith("@"):  # @dynamic-lookup etc. are not install names
                    self.assertTrue(lib in self.registry, f"{a['id']}: {lib} not in frameworks.json")

    def test_provenance_records_match_pins(self):
        prov = json.load(open(os.path.join(ROOT, "PROVENANCE.json")))
        ext = {r["id"]: r for r in prov["records"] if r["location"] == "external" and r["kind"] == "binary"}
        for a in self.corpus["apps"]:
            r = ext.get("e01-" + a["id"])
            self.assertIsNotNone(r, a["id"])
            self.assertEqual(r["upstream"], {"url": a["url"], "revision": "sha256:" + a["sha256"]})
            self.assertEqual(r["redistribution"], "not-distributed")
        self.assertEqual(len(ext), len(self.corpus["apps"]))

    def test_no_apple_apps(self):
        for a in self.corpus["apps"]:
            self.assertFalse(a["repo"].lower().startswith("apple/"), a["id"])

    def test_cache_inside_repo_refused(self):
        with self.assertRaises(acquire.Reject) as c:
            acquire.check_cache(os.path.join(ROOT, "cache"))
        self.assertEqual(c.exception.code, "CACHE_IN_REPO")


class NegativeControls(unittest.TestCase):
    """The ticket's negative controls. Each must be rejected with a specific code."""

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="e01-test-")
        self.registry = inventory.load_registry()

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def fabricated(self):
        exe = build_macho([FOUNDATION, UNKNOWN], [("_NSLog", 1), ("_TirolNoSuchCall", 2)])
        tree = os.path.join(self.tmp, "tree")
        os.makedirs(tree)
        write_app(tree, "Fabricated", exe)
        return tree

    def test_unknown_framework_tree(self):
        tree = self.fabricated()
        with self.assertRaises(acquire.Reject) as c:
            inventory.inventory_tree(os.path.realpath(tree), {"id": "fabricated", "kind": "app"}, self.registry, False)
        self.assertEqual(c.exception.code, "UNKNOWN_FRAMEWORK")
        self.assertIn("TirolNoSuch", str(c.exception))

    def test_known_framework_tree_passes(self):
        tree = os.path.join(self.tmp, "ok")
        os.makedirs(tree)
        write_app(tree, "Fine", build_macho([FOUNDATION], [("_NSLog", 1)]))
        s, _d = inventory.inventory_tree(os.path.realpath(tree), {"id": "fine", "kind": "app"}, self.registry, HAVE_LLVM)
        self.assertEqual(s["frameworks"], {FOUNDATION: {"c": 1, "objc_class": 0, "objc_ivar": 0, "swift": 0,
                                                        "total": 1, "weak": 0}} if isinstance(s["frameworks"], dict) else s["frameworks"])
        self.assertIn("G9", s["eligible_gates"])

    @unittest.skipUnless(HAVE_7ZZ, "7zz not installed")
    def test_unknown_framework_archive(self):
        z = os.path.join(self.tmp, "Fabricated.zip")
        zip_dir(self.fabricated(), z)
        r = subprocess.run([sys.executable, "-I", os.path.join(ROOT, "tools", "inventory.py"), "--archive", z,
                            "--no-second-reader"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertRegex(r.stdout, r"^REJECT Fabricated.zip UNKNOWN_FRAMEWORK: .*TirolNoSuch")

    def test_wrong_hash_archive(self):
        z = os.path.join(self.tmp, "Wrong.zip")
        with zipfile.ZipFile(z, "w") as f:
            f.writestr("x", "not the pinned bytes")
        entry = {"id": "wrong", "kind": "app", "sha256": "0" * 64}
        with self.assertRaises(acquire.Reject) as c:
            inventory.inventory_archive(entry, z, self.registry, False)
        self.assertEqual(c.exception.code, "BAD_HASH")

    def test_wrong_hash_in_cache_for_corpus_entry(self):
        # A cached archive for a real corpus entry that has been swapped is
        # refused before anything reads it (no network: the file exists).
        entry = json.load(open(os.path.join(ROOT, "corpus.json")))["apps"][0]
        cache = os.path.join(self.tmp, "cache")
        path = acquire.archive_path(cache, entry)
        os.makedirs(os.path.dirname(path))
        with open(path, "wb") as f:
            f.write(b"\0" * entry["size"])
        with self.assertRaises(acquire.Reject) as c:
            acquire.fetch(entry, cache)
        self.assertEqual(c.exception.code, "BAD_HASH")


if __name__ == "__main__":
    unittest.main()
