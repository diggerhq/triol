#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Tests for tools/layer.py. Offline tests always run; the compile tests run when
reproduce.sh sets GSC_CONFIG, GSC_SRC, GSC_OUT and GSC_WORK (fetched inputs)."""
import contextlib, io, json, os, re, shutil, sys, tempfile, unittest

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(HERE, "tools"))
import layer  # noqa: E402

FULL = all(os.environ.get(k) for k in ("GSC_CONFIG", "GSC_SRC", "GSC_OUT", "GSC_WORK"))


class Copy:
    """A scratch copy of the layer directory that layer.py operates on."""

    def __enter__(self):
        self.tmp = tempfile.mkdtemp()
        self.dir = os.path.join(self.tmp, "layer")
        shutil.copytree(HERE, self.dir, ignore=shutil.ignore_patterns("__pycache__"))
        self.saved = (layer.HERE, layer.LAYER, layer.GAPS)
        layer.HERE = self.dir
        layer.LAYER = os.path.join(self.dir, "layer.json")
        layer.GAPS = os.path.join(self.dir, "gaps.json")
        return self

    def path(self, rel):
        return os.path.join(self.dir, rel)

    def edit(self, rel, fn):
        p = self.path(rel)
        with open(p) as f:
            t = f.read()
        with open(p, "w") as f:
            f.write(fn(t))

    def edit_json(self, rel, fn):
        p = self.path(rel)
        d = layer.load(p)
        fn(d)
        with open(p, "w") as f:
            json.dump(d, f, indent=1)

    def __exit__(self, *a):
        layer.HERE, layer.LAYER, layer.GAPS = self.saved
        shutil.rmtree(self.tmp)


def quiet(fn, *a):
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        rc = fn(*a)
    return rc, buf.getvalue()


class Patch(unittest.TestCase):
    ORIG = "a\nb\nc\nd\ne\n"
    P = "hdr\n--- a/Source/x.m\n+++ b/Source/x.m\n@@ -2,3 +2,3 @@\n b\n-c\n+C\n d\n"

    def test_apply(self):
        self.assertEqual(layer.apply_patch(self.P, self.ORIG), "a\nb\nC\nd\ne\n")

    def test_context_mismatch_rejected(self):
        with self.assertRaises(ValueError):
            layer.apply_patch(self.P, "a\nb\nX\nd\ne\n")

    def test_no_fuzz_on_offset(self):
        with self.assertRaises(ValueError):
            layer.apply_patch(self.P, "z\n" + self.ORIG)

    def test_truncated_hunk_rejected(self):
        with self.assertRaises(ValueError):
            layer.parse_patch(self.P.replace(" d\n", ""))

    def test_real_patches_parse(self):
        for t in layer.load(layer.LAYER)["tus"]:
            with open(os.path.join(HERE, t["patch"])) as f:
                old, new, hunks = layer.parse_patch(f.read())
            self.assertEqual(old, "a/Source/" + t["file"])
            self.assertTrue(hunks)


class Casts(unittest.TestCase):
    def test_parse_nested_and_literal_selector(self):
        line = "(((void (*)(id, SEL, id, id))setObj)(self, setSel, ((id (*)(id, SEL, id))getObj)(o, objSel, k), k);"
        self.assertEqual(layer.casts(line), [("void", "id, SEL, id, id", "setObj", "setSel"),
                                             ("id", "id, SEL, id", "getObj", "objSel")])
        line = "((void (*)(id, SEL, id))rem)(self, @selector(removeObject:),"
        self.assertEqual(layer.casts(line)[0][3], "@selector(removeObject:)")

    def test_proto_typedefs(self):
        self.assertEqual(layer.parse_proto("id", "id, SEL, NSUInteger", {"NSUInteger": "unsigned long"}),
                         ("id", "id", "SEL", "unsigned long"))

    def test_abi_type(self):
        self.assertEqual(layer.abi_type("NSString *", None), "id")
        self.assertEqual(layer.abi_type("id<NSCopying>", None), "id")
        self.assertEqual(layer.abi_type("NSUInteger", "unsigned long"), "unsigned long")

    def test_strip_gap(self):
        with open(os.path.join(HERE, "include", layer.PREFIX)) as f:
            h = f.read()
        self.assertNotIn("objc_msg_lookup(receiver", layer.strip_gap(h, "G2"))
        self.assertIn("GSVersionMacros", layer.strip_gap(h, "G2"))
        with self.assertRaises(ValueError):
            layer.strip_gap(h, "G9")


class Offline(unittest.TestCase):
    def test_committed_tree_passes(self):
        self.assertEqual(quiet(layer.cmd_offline)[0], 0)

    def bad(self, change, rel, msg):
        with Copy() as c:
            (c.edit_json if rel.endswith(".json") else c.edit)(rel, change)
            rc, out = quiet(layer.cmd_offline)
        self.assertEqual(rc, 1, out)
        self.assertRegex(out, msg)

    def test_patch_without_lgpl_header(self):
        self.bad(lambda t: t.replace("SPDX-License-Identifier: " + "LGPL-2.0-or-later\n", "", 1),
                 "patches/libs-base/NSArray.m.patch", "keep libs-base's LGPL")

    def test_cast_count_change(self):
        self.bad(lambda d: d["tus"][1].__setitem__("casts", 30), "layer.json", "31 casts, layer.json says 30")

    def test_unreadable_cast(self):
        self.bad(lambda t: t.replace("((id (*)(id, SEL, NSUInteger))imp)(", "((id (*)(id, SEL, NSUInteger))(imp))(", 1),
                 "patches/libs-base/NSArray.m.patch", r"cast not understood: .*\(\(id \(\*\)\(id, SEL, NSUInteger\)\)\(imp\)\)")

    def test_unknown_sel_argument(self):
        self.bad(lambda d: d["tus"][1]["sel_vars"].pop("rlSel"), "layer.json", "SEL argument rlSel has no selector")

    def test_gap_without_negative_control(self):
        self.bad(lambda d: d["gaps"][1]["drop"].__setitem__("expect_fail", {}), "gaps.json", "names no failing TU")

    def test_header_marker_missing(self):
        self.bad(lambda t: t.replace("GS_OBJC4_GAP G4 end", "G4 end"), "include/GSObjC4Compat.h",
                 "gap G4 markers found 0 times")

    def test_results_positive_edited_to_fail(self):
        def f(d):
            d["controls"][0]["tus"]["NSArray.m"].update(result="fail", errors=1, first_error="x: error: y")
        self.bad(f, "results/controls.json", "positive NSArray.m should be ok")

    def test_results_negative_edited_to_pass(self):
        def f(d):
            row = [r for r in d["controls"] if r["id"] == "drop-G2"][0]
            row["tus"]["NSObject.m"].update(result="ok", errors=0, first_error="")
        self.bad(f, "results/controls.json", "drop-G2 NSObject.m should fail")

    def test_results_missing_control(self):
        self.bad(lambda d: d.__setitem__("controls", d["controls"][:-1]), "results/controls.json", "results: controls")


@unittest.skipUnless(FULL, "needs fetched inputs (reproduce.sh)")
class Compile(unittest.TestCase):
    """Against the real sources: removing a fix from the layer itself fails the check."""

    def args(self):
        e = os.environ
        return e["GSC_CONFIG"], e["GSC_SRC"], e["GSC_WORK"], e["GSC_OUT"]

    def run_layer(self, c):
        gsc, src, work, out = self.args()
        return quiet(layer.cmd_run, gsc, src, work, out, os.path.join(c.tmp, "res"))

    def test_removed_protocol_shim_fails_nsobject(self):
        with Copy() as c:
            os.unlink(c.path("include/objc/Protocol.h"))
            rc, out = self.run_layer(c)
        self.assertEqual(rc, 1)
        self.assertRegex(out, r"FAIL positive: NSObject.m should compile, got .*duplicate interface definition")

    def test_removed_msg_lookup_mapping_fails_nsobject(self):
        with Copy() as c:
            # delete just the mapping line, keeping the gap markers
            c.edit("include/GSObjC4Compat.h", lambda t: re.sub(r"#define objc_msg_lookup\(.*\n", "", t))
            rc, out = self.run_layer(c)
        self.assertEqual(rc, 1)
        self.assertRegex(out, r"FAIL positive: NSObject.m should compile, got .*objc_msg_lookup")
        self.assertNotRegex(out, r"FAIL positive: NS(Array|Dictionary)")

    def test_removed_imp_cast_fails_nsarray(self):
        # drop one hunk's cast from the NSArray patch: the TU fails at that line
        with Copy() as c:
            c.edit("patches/libs-base/NSArray.m.patch",
                   lambda t: t.replace("+	  stackbuf[i] = ((id (*)(id, SEL, NSUInteger))imp)(self, @selector(objectAtIndex:), p);",
                                       "+	  stackbuf[i] = (*imp)(self, @selector(objectAtIndex:), p);"))
            c.edit_json("layer.json", lambda d: d["tus"][1].__setitem__("casts", 30))
            rc, out = self.run_layer(c)
        self.assertEqual(rc, 1)
        self.assertRegex(out, r"FAIL positive: NSArray.m should compile, got .*NSArray.m:451:.*too many arguments")

    def test_audit_passes(self):
        gsc, src, work, out = self.args()
        rc, txt = quiet(layer.cmd_audit, gsc, src, work, out)
        self.assertEqual(rc, 0, txt)

    def test_audit_rejects_wrong_prototype(self):
        # int instead of NSUInteger compiles, but is the wrong arm64 call: the audit must catch it
        gsc, src, work, out = self.args()
        with Copy() as c:
            c.edit("patches/libs-base/NSArray.m.patch",
                   lambda t: t.replace("((id (*)(id, SEL, NSUInteger))imp)", "((id (*)(id, SEL, int))imp)"))
            rc, txt = quiet(layer.cmd_audit, gsc, src, work, out)
        self.assertEqual(rc, 1)
        self.assertRegex(txt, r"cast \('id', 'id', 'SEL', 'int'\) but objectAtIndex: is declared")

    def test_audit_rejects_pointer_return(self):
        # void * instead of id also compiles; a cast with a pointer return must still be read and audited
        gsc, src, work, out = self.args()
        with Copy() as c:
            c.edit("patches/libs-base/NSDictionary.m.patch",
                   lambda t: t.replace("val = ((id (*)(id, SEL, id))ofk)", "val = ((void * (*)(id, SEL, id))ofk)", 1))
            rc, txt = quiet(layer.cmd_audit, gsc, src, work, out)
        self.assertEqual(rc, 1)
        self.assertRegex(txt, r"audited 70 casts")
        self.assertRegex(txt, r"cast \('void \*', 'id', 'SEL', 'id'\) but objectForKey: is declared")

    def test_audit_rejects_wrong_selector_table(self):
        gsc, src, work, out = self.args()
        with Copy() as c:
            c.edit_json("layer.json", lambda d: d["tus"][1]["sel_vars"].__setitem__("remSel", "removeObject:"))
            rc, txt = quiet(layer.cmd_audit, gsc, src, work, out)
        self.assertEqual(rc, 1)
        self.assertRegex(txt, r"remSel is assigned \['removeObjectAtIndex:'\] upstream")


if __name__ == "__main__":
    unittest.main()
