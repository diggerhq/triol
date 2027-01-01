"""U14 tests: positive checks on the committed list and negative controls.

Needs swift-demangle (see tools/binds.py demangler()). No archives or network.
"""
import copy
import json
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(ROOT, "tools"))
import binds  # noqa: E402

COMMITTED = json.load(open(binds.BINDS))
BY_SYM = {r["symbol"]: r for r in COMMITTED["binds"]}


def one(sym, **changes):
    """A one-bind list built from a committed bind, with fields changed."""
    r = copy.deepcopy(BY_SYM[sym])
    r.update(changes)
    return {"binds": [r]}


def codes(errors):
    return sorted({e.split()[1] for e in errors})


class Positive(unittest.TestCase):
    def test_committed_list_round_trips(self):
        self.assertEqual(binds.verify(COMMITTED), [])

    def test_every_swiftui_app_of_e01_is_listed(self):
        inv = os.path.join(binds.E01, "inventory")
        want = sorted(json.load(open(os.path.join(inv, f)))["id"] for f in os.listdir(inv)
                      if any("/SwiftUI.framework/" in k for k in json.load(open(os.path.join(inv, f)))["frameworks"]))
        self.assertEqual(COMMITTED["apps"], want)

    def test_import_sites_match_e01_counts(self):
        # Independent recount: E01's committed per-framework totals.
        inv = os.path.join(binds.E01, "inventory")
        total = sum(json.load(open(os.path.join(inv, f)))["frameworks"].get(binds.SWIFTUI, {}).get("total", 0)
                    for f in os.listdir(inv))
        self.assertEqual(COMMITTED["source"]["import_sites"], total)

    def test_every_bind_has_a_known_feature(self):
        ids = {f for f, _, _ in binds.load_features()}
        for r in COMMITTED["binds"]:
            self.assertIn(r["feature"], ids, r["symbol"])
            self.assertEqual(binds.feature_of(binds.load_features(), binds.feature_key(r)), r["feature"])

    def test_nested_extension_owner(self):
        r = BY_SYM["_$s7SwiftUI4EdgeOAAE6CornerO5StyleVMn"]
        self.assertEqual(r["owner_path"], ["SwiftUI", "O Edge", "E SwiftUI", "O Corner", "V Style"])


class WrongTypeIsCaught(unittest.TestCase):
    """A symbol demangled to the wrong type must fail the owner round trip."""

    def test_parent_instead_of_nested_type(self):
        s = "_$s7SwiftUI4EdgeOAAE6CornerO5StyleVMn"
        e = binds.verify(one(s, owner="SwiftUI.Edge.Corner", owner_path=["SwiftUI", "O Edge", "E SwiftUI", "O Corner"]))
        self.assertEqual(codes(e), ["WRONG_TYPE"])

    def test_protocol_instead_of_conforming_generic_type(self):
        s = "_$s7SwiftUI19NavigationSplitViewVyxq_q0_GAA0E0AAMc"
        e = binds.verify(one(s, owner="SwiftUI.View", owner_path=["SwiftUI", "P View"]))
        self.assertEqual(codes(e), ["WRONG_TYPE"])

    def test_struct_recorded_as_enum(self):
        s = "_$s7SwiftUI4TextVMn"
        e = binds.verify(one(s, owner_path=["SwiftUI", "O Text"]))
        self.assertEqual(codes(e), ["WRONG_TYPE"])

    def test_wrong_module(self):
        s = "_$s7SwiftUI4TextVMn"
        e = binds.verify(one(s, owner="SwiftUICore.Text", owner_path=["SwiftUICore", "V Text"]))
        self.assertEqual(codes(e), ["WRONG_TYPE"])

    def test_foreign_type_lost_extension_context(self):
        s = "_$s10Foundation15AttributeScopesO7SwiftUIE0D12UIAttributesV014UnderlineStyleB0ON"
        r = BY_SYM[s]
        path = [p for p in r["owner_path"] if not p.startswith("E ")]
        e = binds.verify(one(s, owner_path=path))
        self.assertEqual(codes(e), ["WRONG_TYPE"])

    def test_display_name_disagrees_with_path(self):
        s = "_$s7SwiftUI4TextVMn"
        e = binds.verify(one(s, owner="SwiftUI.Image"))
        self.assertEqual(codes(e), ["WRONG_TYPE"])

    def test_consistently_wrong_owner_choice_is_caught(self):
        # A bug in analyse() that picks the protocol as a conformance's owner
        # would write that wrong owner into the list and agree with itself on
        # the node round trip; the spelling check must still catch it.
        s = "_$s7SwiftUI19NavigationSplitViewVyxq_q0_GAA0E0AAMc"
        orig = binds.analyse

        def swapped(tree):
            a = orig(tree)
            if a["protocol_node"] is not None:
                a = dict(a, owner_node=a["protocol_node"])
            return a
        mangled = s[1:]
        a = swapped(binds.demangle_trees([mangled])[mangled])
        path = binds.owner_path(a["owner_node"])
        binds.analyse = swapped
        try:
            e = binds.verify(one(s, owner=binds.display(path), owner_path=path))
        finally:
            binds.analyse = orig
        self.assertEqual(path, ["SwiftUI", "P View"])
        self.assertEqual(codes(e), ["WRONG_TYPE"])
        self.assertTrue(any("does not spell" in x for x in e), e)


class SymbolRoundTrip(unittest.TestCase):
    def test_non_canonical_mangling_is_caught(self):
        # Same meaning, spelled without the module substitution: a demangler
        # that accepts it but a remangler that does not give it back.
        s = "_$s7SwiftUI19NavigationSplitViewVyxq_q0_GAA0E0AAMc"
        bad = "_$s7SwiftUI19NavigationSplitViewVyxq_q0_G7SwiftUI0E0AAMc"
        e = binds.verify(one(s, symbol=bad))
        self.assertIn("NOT_ROUNDTRIP", codes(e))

    def test_wrong_kind_is_caught(self):
        s = "_$s7SwiftUI4TextVMn"
        e = binds.verify(one(s, kind="TypeMetadataAccessFunction"))
        self.assertIn("WRONG_KIND", codes(e))


class Build(unittest.TestCase):
    def test_detail_with_wrong_hash_is_rejected(self):
        import tempfile
        with tempfile.TemporaryDirectory() as d:
            inv = os.path.join(binds.E01, "inventory", "fsnotes.json")
            fake = {"images": {}}
            for f in os.listdir(os.path.join(binds.E01, "inventory")):
                app = f[:-5]
                json.dump(fake, open(os.path.join(d, f"{app}.detail.json"), "w"))
            self.assertTrue(os.path.exists(inv))
            with self.assertRaises(binds.Fail) as cm:
                binds.load_detail(d)
            self.assertEqual(cm.exception.code, "DETAIL_HASH")

    def test_unmatched_bind_has_no_feature(self):
        self.assertIsNone(binds.feature_of(binds.load_features(), "SwiftUI.NotARealType"))


if __name__ == "__main__":
    unittest.main()
