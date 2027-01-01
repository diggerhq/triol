#!/usr/bin/env python3
"""I01 tests: positive import, negative control, check, image and dylib report.

Offline and standard-library only. Vector files are materialized in temporary
directories; fonts and Mach-O headers are generated here, never copied.
"""

import io
import json
import os
import shutil
import struct
import sys
import tempfile
import unittest
from contextlib import redirect_stdout

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import imports  # noqa: E402

RULES = imports.load_rules()
POL = imports.a11.load_policy()


def sfnt(names):
    """A minimal sfnt holding only a 'name' table (platform 3, UTF-16BE)."""
    recs, pool = [], b""
    for nid, s in sorted((int(k), v) for k, v in names.items()):
        raw = s.encode("utf-16-be")
        recs.append(struct.pack(">HHHHHH", 3, 1, 0x409, nid, len(raw), len(pool)))
        pool += raw
    table = struct.pack(">HHH", 0, len(recs), 6 + 12 * len(recs)) + b"".join(recs) + pool
    head = struct.pack(">IHHHH", 0x00010000, 1, 16, 0, 0)
    entry = struct.pack(">4sIII", b"name", 0, 12 + 16, len(table))
    return head + entry + table


def macho(filetype):
    """A Mach-O 64 header for arm64 with no load commands (generated, not Apple code)."""
    ft = {"execute": 2, "dylib": 6}[filetype]
    return struct.pack("<IiiIIIII", 0xFEEDFACF, 0x0100000C, 0, ft, 0, 0, 0, 0)


def materialize(files, root):
    for rel, spec in files.items():
        full = os.path.join(root, rel)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        if "text" in spec:
            data = spec["text"].encode()
        elif "hex" in spec:
            data = bytes.fromhex(spec["hex"])
        elif "sfnt" in spec:
            data = sfnt(spec["sfnt"])
        else:
            data = macho(spec["macho"])
        with open(full, "wb") as f:
            f.write(data)


def dump(obj, path):
    with open(path, "w", encoding="utf-8") as f:
        json.dump(obj, f)


def load(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def text(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def vector(name):
    with open(os.path.join(HERE, "vectors", name), encoding="utf-8") as f:
        return json.load(f)


def run(*argv):
    buf = io.StringIO()
    with redirect_stdout(buf):
        code = imports.main(["--json", *argv])
    return code, json.loads(buf.getvalue())


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="i01-test-")
        self.repo = os.path.join(self.tmp, "repo")
        os.makedirs(self.repo)

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def import_positive(self):
        v = vector("positive.json")
        src = os.path.join(self.tmp, "upstream")
        materialize(v["files"], src)
        spec = os.path.join(self.tmp, "spec.json")
        with open(spec, "w") as f:
            json.dump(v["spec"], f)
        return v, run("--root", self.repo, "import", spec, "--source", src)


class Positive(Base):
    def test_import_passes(self):
        v, (code, res) = self.import_positive()
        self.assertEqual(code, 0, res["errors"])
        self.assertEqual(res["licenses"], v["expect"]["licenses"])
        self.assertEqual(res["a11_records"], 5)  # 3 licences + notice + report
        d = os.path.join(self.repo, "third_party/example")
        for fn in ("PROVENANCE.json", "SPDX.json", "NOTICE"):
            self.assertTrue(os.path.exists(os.path.join(d, fn)), fn)
        self.assertFalse(os.path.exists(os.path.join(d, "test/sample/out.metallib")))
        prov = load(os.path.join(d, "PROVENANCE.json"))
        self.assertEqual(prov["import"]["excluded"][0]["deny"], ["BINARY"])
        notice = text(os.path.join(d, "NOTICE"))
        self.assertIn("Copyright \u00a9 2020 Apple Inc.", notice)
        self.assertIn("Licence MPL-2.0: 2 files; text: LICENSES/MPL-2.0.txt", notice)

    def test_apple_mit_sample_is_not_denied(self):
        v = vector("positive.json")
        src = os.path.join(self.tmp, "u")
        materialize(v["files"], src)
        hits = imports.deny_scan(src, imports.walk(src), RULES)
        self.assertEqual([h["file"] for h in hits], ["test/sample/out.metallib"])

    def test_check_catches_tampering(self):
        _, (code, _) = self.import_positive()
        self.assertEqual(code, 0)
        p = os.path.join(self.repo, "third_party/example/src/core.cpp")
        with open(p, "a") as f:
            f.write("// local edit\n")
        with open(os.path.join(self.repo, "third_party/example/src/new.c"), "w") as f:
            f.write("int n;\n")
        code, res = run("--root", self.repo, "check", "third_party/example")
        self.assertEqual(code, 1)
        got = {(e["code"], e["file"]) for e in res["errors"]}
        self.assertIn(("DIGEST_MISMATCH", "src/core.cpp"), got)
        self.assertIn(("UNRECORDED_FILE", "src/new.c"), got)
        self.assertIn(("A11_DIGEST_MISMATCH", "third_party/example/src/core.cpp"), got)

    def test_unlicensed_file_fails(self):
        v = vector("positive.json")
        del v["files"]["LICENSE"]
        src = os.path.join(self.tmp, "u")
        materialize(v["files"], src)
        s = imports.scan_tree(src, imports.walk(src), RULES, POL, (), v["spec"]["exclude"])
        self.assertIn(("LICENSE_UNKNOWN", "src/core.cpp"),
                      {(e["code"], e["file"]) for e in s["errors"]})

    def test_mutable_revision_refused(self):
        with self.assertRaises(SystemExit) as cm:
            imports.fetch({"url": "https://example.invalid/x", "revision": "main"},
                          os.path.join(self.tmp, "f"))
        self.assertIn("MUTABLE_REVISION", str(cm.exception))


class Negative(Base):
    def scan(self, rules=RULES):
        v = vector("negative.json")
        src = os.path.join(self.tmp, "neg")
        materialize(v["files"], src)
        s = imports.scan_tree(src, imports.walk(src), rules, POL)
        return v, {(e["code"], e["file"]) for e in s["errors"]}

    def test_each_file_named(self):
        v, got = self.scan()
        want = {(e["code"], e["file"]) for e in v["expect"]}
        self.assertEqual(want - got, set())
        self.assertFalse(any(f == "src/ok.c" for _, f in got))

    def test_import_refused_and_nothing_written(self):
        v = vector("negative.json")
        src = os.path.join(self.tmp, "neg")
        materialize(v["files"], src)
        spec = os.path.join(self.tmp, "spec.json")
        with open(spec, "w") as f:
            json.dump({"name": "neg", "url": "https://example.invalid/n",
                       "revision": "0" * 40, "approved_by": "x"}, f)
        code, res = run("--root", self.repo, "import", spec, "--source", src)
        self.assertEqual(code, 1)
        self.assertFalse(os.path.exists(os.path.join(self.repo, "third_party/neg")))
        named = {e["file"] for e in res["errors"]}
        for e in v["expect"]:
            self.assertIn(e["file"], named)

    def test_control_fails_without_rules(self):
        """The rules, not the fixture, reject: with them removed the Apple font passes."""
        bare = dict(RULES, deny_name=[], deny_text=[], apple_font_families=[],
                    apple_media_phrases=[])
        _, got = self.scan(bare)
        self.assertNotIn(("APPLE_FONT", "fonts/SFPro-Regular.ttf"), got)
        self.assertNotIn(("APPLE_DRIVER_LICENSE",
                          "drivers/ExampleDriver/ExampleDriver.bin"), got)

    def test_open_font_not_apple(self):
        d = os.path.join(self.tmp, "f")
        materialize({"Inter.ttf": {"sfnt": {"0": "Copyright 2027 Example Foundry",
                                            "1": "Inter"}}}, d)
        self.assertEqual(imports.deny_scan(d, ["Inter.ttf"], RULES), [])

    def test_apple_artwork_and_sounds(self):
        d = os.path.join(self.tmp, "m")
        materialize({"art/icon.png": {"text": "\u0089PNG tEXtCopyright Apple Inc. synthetic"},
                     "sounds/Sosumi.aiff": {"hex": "464f524d"},
                     "art/plain.png": {"hex": "89504e47"}}, d)
        got = {(h["code"], h["file"]) for h in imports.deny_scan(d, imports.walk(d), RULES)}
        self.assertEqual(got, {("APPLE_MEDIA", "art/icon.png"),
                               ("APPLE_SOUND", "sounds/Sosumi.aiff")})


class ImageAndDylibs(Base):
    def write(self, rel, text):
        p = os.path.join(self.repo, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as f:
            f.write(text)

    def test_image_notice_and_report(self):
        _, (code, _) = self.import_positive()
        self.assertEqual(code, 0)
        m = os.path.join(self.tmp, "map.json")
        dump({"dylibs": {"libexample.dylib": ["third_party/example/src/**"]}}, m)
        out = os.path.join(self.tmp, "image")
        code, res = run("--root", self.repo, "image", "third_party/example", "--out", out,
                        "--dylibs", m)
        self.assertEqual(code, 0, res["errors"])
        self.assertIn("example", text(os.path.join(out, "NOTICE")))
        self.assertEqual(len(os.listdir(os.path.join(out, "LICENSES"))), 3)
        rep = load(os.path.join(out, "dylib-licenses.json"))
        self.assertEqual(rep["dylibs"][0]["licenses"], {"0BSD": 1, "MPL-2.0": 1})
        self.assertEqual(rep["dylibs"][0]["boundary"], "weak")

    def test_copyleft_conflict_visible(self):
        for rel, tag in (("third_party/x/a.c", "GPL-3.0-or-later"),
                         ("third_party/x/b.c", "APSL-2.0"),
                         ("third_party/y/c.c", "GPL-3.0-or-later"),
                         ("third_party/y/d.c", "MIT")):
            self.write(rel, f"// SPDX-License-Identifier: {tag}\n")
        for d in ("x", "y"):
            base = os.path.join(self.repo, "third_party", d)
            files = imports.walk(base)
            lic = imports.scan_licenses(base, files, RULES)
            self.write(f"third_party/{d}/SPDX.json", json.dumps({"files": [
                {"path": r, "license": lic[r]["license"]} for r in files]}))
        m = os.path.join(self.tmp, "map.json")
        dump({"dylibs": {"libbad.dylib": ["third_party/x/**"],
                              "libxpc.dylib": ["third_party/y/**"]}}, m)
        code, res = run("--root", self.repo, "dylibs", m)
        self.assertEqual(code, 1)
        self.assertEqual([(e["code"], e["file"]) for e in res["errors"]],
                         [("COPYLEFT_CONFLICT", "libbad.dylib")])
        rows = {r["dylib"]: r["boundary"] for r in res["dylibs"]}
        self.assertEqual(rows, {"libbad.dylib": "strong", "libxpc.dylib": "strong"})

    def test_missing_licence_text_blocks_image(self):
        v = vector("positive.json")
        del v["files"]["LICENSES/MPL-2.0.txt"]
        src = os.path.join(self.tmp, "u")
        materialize(v["files"], src)
        spec = os.path.join(self.tmp, "spec.json")
        dump(v["spec"], spec)
        self.assertEqual(run("--root", self.repo, "import", spec, "--source", src)[0], 0)
        code, res = run("--root", self.repo, "image", "third_party/example",
                        "--out", os.path.join(self.tmp, "img"))
        self.assertEqual(code, 1)
        self.assertEqual(res["errors"][0]["code"], "LICENSE_TEXT_MISSING")


if __name__ == "__main__":
    unittest.main()
