"""C01 checks that run without a Mac: committed native evidence, comparison, negative controls."""
import copy
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import native  # noqa: E402
from native import A09  # noqa: E402

RECORDS = native.load_records(native.EXPECTED)


def rec(cid):
    return copy.deepcopy(RECORDS[cid])


class Committed(unittest.TestCase):
    def test_verify_passes(self):
        self.assertEqual(native.verify(), [])

    def test_every_case_recorded_native(self):
        cases = A09.load_cases(native.CASES)
        self.assertEqual(sorted(c["id"] for c in cases), sorted(RECORDS))
        for r in RECORDS.values():
            self.assertEqual(r["capture"]["native_status"], "native")
            self.assertEqual(r["capture"]["host"]["translated"], "0")
            self.assertEqual(r["capture"]["host"]["page_size"], "16384")

    def test_case_classes_present(self):
        ids = list(RECORDS)
        for prefix in ("empty-", "normal-", "long-", "unicode-", "fail-"):
            self.assertTrue(any(i.startswith(prefix) for i in ids), prefix)
        fails = [r for r in RECORDS.values() if r["outcome"]["exit"] != 0]
        self.assertGreaterEqual(len(fails), 8)
        self.assertTrue(any(r["outcome"]["signal"] for r in RECORDS.values()))

    def test_sessions_identical(self):
        a = json.loads((native.EVIDENCE / "summary-a.json").read_text())
        b = json.loads((native.EVIDENCE / "summary-b.json").read_text())
        self.assertEqual(a["native_status"], "native")
        self.assertEqual({k: v["record_sha256"] for k, v in a["cases"].items()},
                         {k: v["record_sha256"] for k, v in b["cases"].items()})
        self.assertEqual({v["result"] for v in a["cases"].values()}, {"captured"})

    def test_compiler_runtime_resolved_from_libsystem(self):
        lay = json.loads(native.MANIFEST.read_text())["layout"]
        self.assertIn("___udivti3", lay["undefined"])
        self.assertIn("___chkstk_darwin", lay["undefined"])
        binds = {b["symbol"]: b["library"] for b in native.load_facts()["binds"]}
        self.assertEqual(binds["___udivti3"], "libSystem")
        self.assertEqual(binds["___chkstk_darwin"], "libSystem")

    def test_no_raw_apple_tool_dumps(self):
        self.assertFalse((native.EVIDENCE / "inspect").exists())
        self.assertFalse((native.EVIDENCE / "build.log").exists())
        for p in [*native.EVIDENCE.rglob("*.json"), *native.EXPECTED.rglob("*.json"), native.MANIFEST]:
            self.assertNotIn("MacOSX.sdk", p.read_text(), p.name)
            self.assertNotIn("-syslibroot", p.read_text(), p.name)

    def test_no_binaries_committed(self):
        for p in HERE.rglob("*"):
            if p.is_file() and "__pycache__" not in p.parts:
                head = p.read_bytes()[:4]
                self.assertNotIn(head, (b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe", b"\x7fELF"), str(p))


class Negative(unittest.TestCase):
    def test_flipped_stdout_byte(self):
        r = rec("normal-echo")
        b = bytearray(bytes.fromhex(r["outcome"]["stdout_hex"]))
        b[3] ^= 1
        r["outcome"]["stdout_hex"] = bytes(b).hex()
        self.assertIn("stdout differs at byte 3", A09.compare(RECORDS["normal-echo"], r)[0])

    def test_changed_exit(self):
        r = rec("fail-code-9")
        r["outcome"]["exit"] = 1
        self.assertTrue(A09.compare(RECORDS["fail-code-9"], r))

    def test_signal_reported_as_exit(self):
        r = rec("fail-abort-signal")
        r["outcome"].update(exit=134, signal=None)
        self.assertTrue(A09.compare(RECORDS["fail-abort-signal"], r))

    def test_strerror_text_change(self):
        r = rec("fail-read-directory")
        r["outcome"]["stderr_hex"] = b"read .: errno 21: EISDIR\n".hex()
        self.assertTrue(A09.compare(RECORDS["fail-read-directory"], r))

    def test_rebuilt_substitute(self):
        r = rec("normal-echo")
        r["artifact"]["sha256"] = "0" * 64
        self.assertIn("rebuilt substitute", " ".join(A09.compare(RECORDS["normal-echo"], r)))

    def test_native_claim_on_linux_host(self):
        r = rec("normal-echo")
        r["capture"]["host"].update(os="linux", arch="aarch64")
        self.assertIn("native claimed without a Darwin arm64 host", A09.validate(r))

    def test_native_claim_translated(self):
        r = rec("normal-echo")
        r["capture"]["host"]["translated"] = "1"
        self.assertTrue(A09.validate(r))

    def test_missing_and_extra_records(self):
        with tempfile.TemporaryDirectory() as t:
            e, o = Path(t, "e"), Path(t, "o")
            shutil.copytree(native.EXPECTED, e)
            shutil.copytree(native.EXPECTED, o)
            self.assertEqual(native.compare_dirs(e, o), [])
            (o / "unicode-echo.json").unlink()
            shutil.copy(e / "normal-echo.json", o / "normal-echo-copy.json")
            div = native.compare_dirs(e, o)
            self.assertIn("unicode-echo: missing observed record", div)
            self.assertIn("normal-echo-copy: extra observed record", div)


class VerifyDetects(unittest.TestCase):
    """verify() must fail when the committed tree drifts from what was captured."""

    def setUp(self):
        self.t = Path(tempfile.mkdtemp())
        for name in ("src", "expected", "evidence"):
            shutil.copytree(HERE / name, self.t / name)
        for name in ("manifest.json", "cases.json"):
            shutil.copy(HERE / name, self.t / name)
        self.saved = {k: getattr(native, k) for k in ("SRC", "EXPECTED", "EVIDENCE", "MANIFEST", "CASES")}
        native.SRC = self.t / "src" / "probe.c"
        native.EXPECTED = self.t / "expected"
        native.EVIDENCE = self.t / "evidence"
        native.MANIFEST = self.t / "manifest.json"
        native.CASES = self.t / "cases.json"

    def tearDown(self):
        for k, v in self.saved.items():
            setattr(native, k, v)
        shutil.rmtree(self.t)

    def test_control_passes(self):
        self.assertEqual(native.verify(), [])

    def test_source_drift(self):
        native.SRC.write_bytes(native.SRC.read_bytes() + b"\n")
        self.assertIn("src/probe.c no longer matches", " ".join(native.verify()))

    def test_pending_record(self):
        p = native.EXPECTED / "normal-echo.json"
        r = json.loads(p.read_text())
        r["capture"]["native_status"] = "pending"
        r["capture"]["kind"] = "host-self-test"
        p.write_text(json.dumps(r))
        self.assertIn("normal-echo: not a native record", native.verify())

    def edit_record(self, cid, change):
        p = native.EXPECTED / f"{cid}.json"
        r = json.loads(p.read_text())
        change(r["outcome"])
        p.write_text(json.dumps(r, indent=1, sort_keys=True) + "\n")

    def test_edited_exit(self):
        self.edit_record("fail-code-9", lambda o: o.update(exit=8))
        self.assertIn("fail-code-9: record differs from the captured record (sha256 not in summaries)", native.verify())

    def test_edited_stdout(self):
        self.edit_record("normal-echo", lambda o: o.update(stdout_hex=o["stdout_hex"][:-2] + "0a0a"))
        self.assertTrue(any(e.startswith("normal-echo: record differs") for e in native.verify()))

    def test_summary_rewritten_to_match(self):
        self.edit_record("fail-code-9", lambda o: o.update(exit=8))
        r = json.loads((native.EXPECTED / "fail-code-9.json").read_text())
        for side in ("a", "b"):
            p = native.EVIDENCE / f"summary-{side}.json"
            s = json.loads(p.read_text())
            s["cases"]["fail-code-9"]["record_sha256"] = native.sha256(json.dumps(r, sort_keys=True).encode())
            p.write_text(json.dumps(s, indent=1, sort_keys=True) + "\n")
        errs = native.verify()
        self.assertIn("summary-a.json does not match its sha256 in manifest.json", errs)
        self.assertNotIn("fail-code-9: record differs from the captured record (sha256 not in summaries)", errs)

    def test_sessions_disagree(self):
        p = native.EVIDENCE / "summary-b.json"
        s = json.loads(p.read_text())
        s["cases"]["normal-echo"]["record_sha256"] = "0" * 64
        p.write_text(json.dumps(s, indent=1, sort_keys=True) + "\n")
        self.assertIn("the two capture sessions' summaries disagree", native.verify())

    def test_case_argv_changed(self):
        doc = json.loads(native.CASES.read_text())
        doc["cases"][0]["argv"].append("extra")
        native.CASES.write_text(json.dumps(doc))
        self.assertTrue(any("argv differs" in e for e in native.verify()))

    def edit_facts(self, change, repin=False):
        p = native.EVIDENCE / "facts.json"
        d = json.loads(p.read_text())
        change(d)
        p.write_text(json.dumps(d, indent=1, sort_keys=True) + "\n")
        if repin:
            m = json.loads(native.MANIFEST.read_text())
            m["capture"]["facts_sha256"] = native.sha256(p.read_bytes())
            native.MANIFEST.write_text(json.dumps(m, indent=1, sort_keys=True) + "\n")
        return native.verify()

    def test_facts_edited(self):
        errs = self.edit_facts(lambda d: d["os"].update(page_size="4096"))
        self.assertIn("facts.json does not match its sha256 in manifest.json", errs)

    def test_arm64e_in_facts(self):
        errs = self.edit_facts(lambda d: d["layout"].update(cpusubtype="E"), repin=True)
        self.assertTrue(any("cpusubtype" in e for e in errs))
        self.assertIn("layout facts in manifest differ from evidence/facts.json", errs)

    def test_custom_entry_in_link_plan(self):
        errs = self.edit_facts(lambda d: d["link_plan"].update(custom_entry=True), repin=True)
        self.assertIn("link plan is not a normal dynamic arm64 link against libSystem", errs)

    def test_extra_lib_in_link_plan(self):
        errs = self.edit_facts(lambda d: d["link_plan"]["libs"].append("-lc++"), repin=True)
        self.assertIn("link plan is not a normal dynamic arm64 link against libSystem", errs)

    def test_bind_from_other_library(self):
        def change(d):
            next(b for b in d["binds"] if b["symbol"] == "___udivti3")["library"] = "libclang_rt"
        errs = self.edit_facts(change, repin=True)
        self.assertIn("binds are not exactly the undefined symbols, all from libSystem", errs)

    def test_translated_host(self):
        errs = self.edit_facts(lambda d: d["os"].update(translated="1"), repin=True)
        self.assertIn("facts.json host is not untranslated with 16 KiB pages", errs)

    def test_facts_for_other_binary(self):
        errs = self.edit_facts(lambda d: d["build"].update(probe_sha256="0" * 64), repin=True)
        self.assertIn("facts.json build differs from the frozen artifact", errs)


class Layout(unittest.TestCase):
    def setUp(self):
        self.f = native.layout_facts()
        self.assertEqual(native.check_layout(self.f), [])

    def bad(self, **change):
        f = copy.deepcopy(self.f)
        f.update(change)
        return native.check_layout(f)

    def test_rejects(self):
        self.assertTrue(self.bad(cpusubtype="E"))
        self.assertTrue(self.bad(thin=False))
        self.assertTrue(self.bad(filetype="DYLIB"))
        self.assertTrue(self.bad(load_commands=["LC_UNIXTHREAD"]))
        self.assertTrue(self.bad(dylinker=[]))
        self.assertTrue(self.bad(dylibs=["/usr/lib/libSystem.B.dylib", "/usr/lib/libc++.1.dylib"]))
        self.assertTrue(self.bad(build_version={"platform": 2, "minos": "27.2", "sdk": "27.2"}))
        self.assertTrue(self.bad(entryoff=0))
        segs = copy.deepcopy(self.f["segments"])
        segs[2]["vmsize"] = "1000"
        self.assertTrue(self.bad(segments=segs))


@unittest.skipUnless(shutil.which("cc"), "no C compiler")
class LinuxBuild(unittest.TestCase):
    """The source builds with the recorded flags off Darwin; such a build never counts as native."""

    def test_linux_substitute_rejected(self):
        with tempfile.TemporaryDirectory() as t:
            b = native.build(Path(t, "b"))
            self.assertNotEqual(b["probe_sha256"], json.loads(native.MANIFEST.read_text())["artifact"]["sha256"])
            cases = [c for c in A09.load_cases(native.CASES) if c["id"] == "normal-echo"]
            s = native.capture(Path(t, "b", "probe"), b, Path(t, "c"), repeat=2, cases=cases)
            self.assertEqual(s["native_status"], "pending")
            obs = json.loads(Path(t, "c", "records", "normal-echo.json").read_text())
            self.assertEqual(obs["outcome"]["stdout_hex"], RECORDS["normal-echo"]["outcome"]["stdout_hex"])
            self.assertIn("rebuilt substitute", " ".join(A09.compare(RECORDS["normal-echo"], obs)))

    def test_build_record_mismatch(self):
        with tempfile.TemporaryDirectory() as t:
            b = native.build(Path(t, "b"))
            b["probe_sha256"] = "0" * 64
            with self.assertRaises(native.NativeError):
                native.artifact_block(Path(t, "b", "probe"), b)


if __name__ == "__main__":
    unittest.main()
