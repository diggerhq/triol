#!/usr/bin/env python3
"""I01 tests: positive import, negative control, check, image and dylib report.

Offline and standard-library only. Vector files are materialized in temporary
directories; fonts and Mach-O headers are generated here, never copied.
"""

import io
import json
import os
import shutil
import stat
import struct
import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch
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


class Archives(Base):
    def setUp(self):
        super().setUp()
        self.v = vector("zip.json")
        base = vector("positive.json")
        self.spec = dict(base["spec"], type="zip", strip=self.v["strip"],
                         subset=self.v["subset"])
        self.files = {p: base["files"][p]["text"].encode() for p in self.v["subset"]}

    def archive(self, extra=None):
        data = io.BytesIO()
        with zipfile.ZipFile(data, "w", zipfile.ZIP_DEFLATED) as z:
            z.writestr("package/", b"")
            for name, body in self.files.items():
                z.writestr("package/" + name, body)
            z.writestr("package/skipped", macho("execute"))
            if extra:
                z.writestr(extra, b"target")
        return data.getvalue()

    def ingest(self, data, revision=None):
        path = Path(self.tmp, "archive")
        path.write_bytes(data)
        self.spec.update(url=path.as_uri(), revision=revision or "sha256:" + imports.sha256(data))
        spec = os.path.join(self.tmp, "spec.json")
        dump(self.spec, spec)
        return run("--root", self.repo, "import", spec)

    def test_fetched_exception_text(self):
        v = vector("swift.json")
        self.spec["overrides"] = v["spec"]["overrides"]
        expr = self.spec["overrides"][0]["license"]
        grant = Path(self.tmp, "grant")
        grant.write_text(v["files"]["LICENSE.txt"]["text"])
        self.spec["license_texts"] = {expr: {"url": grant.as_uri(),
                                             "sha256": imports.sha256(grant.read_bytes())}}
        self.files = {"src/core.cpp": b"int example;"}
        self.spec["subset"] = list(self.files)
        code, result = self.ingest(self.archive())
        self.assertEqual(code, 0, result)
        self.assertEqual(result["licenses"], {expr: 2})
        self.spec["license_texts"]["Apache-2.0"] = self.spec["license_texts"].pop(expr)
        code, result = self.ingest(self.archive())
        self.assertEqual(code, 1)
        self.assertIn("MISSING_RUNTIME_EXCEPTION", {e["code"] for e in result["errors"]})

    def test_zip_lock(self):
        code, result = self.ingest(self.archive())
        self.assertEqual(code, 0, result)
        self.assertEqual(result["licenses"], {"0BSD": 2})
        dest = "third_party/example"
        root = Path(self.repo, dest)
        lock = load(root / "SPDX.json")
        self.assertEqual(lock["revision"], self.spec["revision"])
        self.assertTrue(imports.a11.immutable_revision(lock["revision"]))
        self.assertGreater(result["a11_records"], 0)
        self.assertFalse((root / "skipped").exists())
        self.assertEqual(result["tree_sha256"], self.v["tree_sha256"])
        (root / "src/core.cpp").write_bytes(b"edited")
        code, check = run("--root", self.repo, "check", dest)
        self.assertEqual(code, 1)
        self.assertNotEqual(check["tree_sha256"], result["tree_sha256"])
        self.assertIn("TREE_DIGEST_MISMATCH", {e["code"] for e in check["errors"]})

    def test_zip_scan(self):
        del self.spec["subset"]
        code, result = self.ingest(self.archive())
        self.assertEqual(code, 1)
        self.assertIn("APPLE_BINARY", {e["code"] for e in result["errors"]})

    def test_zip_entries(self):
        for name, error in self.v["reject"].items():
            with self.subTest(name=name), self.assertRaisesRegex(SystemExit, "^" + error):
                entry = zipfile.ZipInfo(name)
                if error == "ZIP_SYMLINK":
                    entry.external_attr = (stat.S_IFLNK | 0o777) << 16
                self.ingest(self.archive(entry))
        self.spec["subset"] = ["absent"]
        with self.assertRaisesRegex(SystemExit, "^ZIP_SUBSET"):
            self.ingest(self.archive())

    def test_zip_limits(self):
        data = self.archive()
        for limit in ("ZIP_DOWNLOAD", "ZIP_TOTAL", "ZIP_FILE", "ZIP_ENTRIES"):
            with self.subTest(limit=limit), patch.object(imports, limit, 1):
                with self.assertRaisesRegex(SystemExit, "^ZIP_SIZE"):
                    self.ingest(data)

    def test_zip_pin_before_parse(self):
        for data in (self.archive(), b"invalid archive"):
            with self.assertRaisesRegex(SystemExit, "^DIGEST_MISMATCH"):
                self.ingest(data, "sha256:" + "0" * 64)
        with self.assertRaisesRegex(SystemExit, "^MUTABLE_REVISION"):
            self.ingest(self.archive(), "sha256:" + "0" * 63)

    def test_tarball_revisions(self):
        self.spec.pop("subset")
        self.spec["type"] = "tarball"
        data = io.BytesIO()
        with tarfile.open(fileobj=data, mode="w") as tar:
            for name, body in self.files.items():
                info = tarfile.TarInfo("package/" + name)
                info.size = len(body)
                tar.addfile(info, io.BytesIO(body))
        for prefix in ("", "sha256:"):
            code, result = self.ingest(data.getvalue(), prefix + imports.sha256(data.getvalue()))
            self.assertEqual(code, 0, result)
            self.assertEqual(result["tree_sha256"], self.v["tree_sha256"])


class RuntimeException(Base):
    def setUp(self):
        super().setUp()
        self.v = vector("swift.json")
        self.dest = Path(self.repo, "third_party/runtime")
        self.expr = self.v["spec"]["overrides"][0]["license"]

    def ingest(self):
        src = Path(self.tmp, "src")
        materialize(self.v["files"], src)
        spec = Path(self.tmp, "spec.json")
        dump(self.v["spec"], spec)
        return run("--root", self.repo, "import", str(spec), "--source", str(src))

    def test_preserve_and_recheck(self):
        code, result = self.ingest()
        self.assertEqual(code, 0, result)
        self.assertEqual(result["licenses"], {self.expr: 3})
        records = load(self.dest / "PROVENANCE.json")["records"]
        self.assertEqual([r["license"] for r in records if r["origin"] == "third-party"],
                         [self.expr, self.expr])
        path = self.dest / "SPDX.json"
        report = load(path)
        for row in report["files"]:
            self.assertEqual(row["license"], self.expr)
            row["license"] = "Apache-2.0"
            dump(report, path)
            code, result = run("--root", self.repo, "check", "third_party/runtime")
            self.assertEqual(code, 1)
            self.assertIn(("MISSING_RUNTIME_EXCEPTION", row["path"]),
                          [(e["code"], e["file"]) for e in result["errors"]])
            row["license"] = self.expr

    def test_flattened_or_omitted_override(self):
        overrides = self.v["spec"]["overrides"]
        overrides[0]["license"] = "Apache-2.0"
        for value in (overrides, []):
            self.v["spec"]["overrides"] = value
            code, result = self.ingest()
            self.assertEqual(code, 1)
            self.assertIn("MISSING_RUNTIME_EXCEPTION", {e["code"] for e in result["errors"]})

    def test_heading_and_header_are_insufficient(self):
        self.v["files"]["LICENSE.txt"]["text"] = self.v["files"]["LICENSE.txt"]["text"].split("As an")[0]
        code, result = self.ingest()
        self.assertEqual(code, 1)
        self.assertIn("RUNTIME_EXCEPTION_TEXT_MISSING", {e["code"] for e in result["errors"]})

    def test_nested_plain_apache(self):
        self.v["files"]["vendor/LICENSE"] = {"text": "Apache License Version 2.0, January 2004"}
        self.v["files"]["vendor/file.c"] = {"text": "int vendor;"}
        self.v["spec"]["overrides"].append({"glob": "vendor/**", "license": "Apache-2.0",
                                             "evidence": "vendor/LICENSE"})
        code, result = self.ingest()
        self.assertEqual(code, 0, result)
        self.assertEqual(result["licenses"], {self.expr: 3, "Apache-2.0": 2})

    def test_with_requires_approved_pair(self):
        self.assertIsNone(imports.license_verdict("Apache-2.0 WITH LLVM-exception", POL))
        for expr in ("Apache-2.0 WITH Made-up-exception", "MIT WITH Swift-exception",
                     "GPL-3.0-only WITH Made-up-exception", "Apache-2.0 WITH",
                     "Apache-2.0+WITH+Swift-exception"):
            self.v["spec"]["overrides"][0]["license"] = expr
            code, result = self.ingest()
            self.assertEqual(code, 1, expr)
            self.assertIn("LICENSE_NOT_ALLOWED", {e["code"] for e in result["errors"]})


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
