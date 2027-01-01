#!/usr/bin/env python3
"""Unit tests for spec/dynamic (C02). Run: python3 -I spec/dynamic/tests/test_dynamic.py -v"""
import copy
import os
import struct
import sys
import unittest
from unittest import mock

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "tools"))
import build as b  # noqa: E402
import check as ck  # noqa: E402
import common as c  # noqa: E402

REAL_LOAD = c.load


def patched(rel_name, fn):
    def fake(rel):
        doc = REAL_LOAD(rel)
        return fn(copy.deepcopy(doc)) if rel == rel_name else doc
    return mock.patch.object(c, "load", side_effect=fake)


class Build(unittest.TestCase):
    def test_outputs_committed_and_deterministic(self):
        p1, g1 = b.build()
        p2, g2 = b.build()
        self.assertEqual(c.dump(p1), c.dump(p2))
        self.assertEqual(c.dump(p1), c.dump(c.load(b.PROFILE)))
        self.assertEqual(c.dump(g1), c.dump(c.load(b.GRAPH)))

    def test_every_import_assigned_or_unsupported(self):
        p, _ = b.build()
        self.assertEqual(len(p["imports"]), 135)
        for i in p["imports"]:
            self.assertTrue(i["providers"] or i["status"] == "unsupported", i["id"])

    def test_untouched_jq_needs_libsystem_and_models_tlv(self):
        p, g = b.build()
        self.assertEqual(p["evidence"]["a12_first_divergence"]["reason"], "missing_dylib")
        self.assertEqual(p["evidence"]["a12_first_divergence"]["detail"], "/usr/lib/libSystem.B.dylib")
        self.assertEqual(g["ranked"][0]["id"], "svc.entropy")
        tls = next(i for i in p["classes"] if i["id"] == "tls.descriptors")
        self.assertEqual(tls["status"], "modeled")
        thunk = next(i for i in p["imports"] if i["symbol"] == "__tlv_bootstrap")
        self.assertEqual(thunk["link"], "modeled")
        self.assertEqual(g["ranked"][0]["status"], "unsupported")

    def test_dropped_descriptor_invalidates_model(self):
        def drop(doc):
            doc["runs"]["plan_untouched_with_provider"]["result"]["tlv"]["count"] = 0
            return doc
        with patched(c.REAL, drop):
            p, _ = b.build()
        tls = next(i for i in p["classes"] if i["id"] == "tls.descriptors")
        self.assertEqual(tls["status"], "planned")

    def test_nothing_is_claimed_implemented(self):
        p, _ = b.build()
        for it in p["classes"] + p["services"] + p["imports"]:
            self.assertIn(it["status"], b.STATUSES)

    def test_unmapped_a12_reason_stops_build(self):
        def add(doc):
            doc["runs"]["survey_untouched"]["result"]["unsupported"].append("mod_term_funcs")
            return doc
        with patched(c.REAL, add):
            with self.assertRaises(SystemExit):
                b.build()

    def test_unknown_provider_stops_build(self):
        def bad(doc):
            doc["services"]["svc.write"]["provider"] = "Z99"
            return doc
        with patched(c.PROVIDERS, bad):
            with self.assertRaises(SystemExit):
                b.build()

    def test_no_model_evidence_means_planned_not_modeled(self):
        def fail(doc):
            doc["runs"]["plan_untouched_with_provider"]["result"] = {"status": "fail", "unresolved_binds": 1,
                                                                 "main_binds": 0, "main_rebases": 0}
            return doc
        with patched(c.REAL, fail):
            p, _ = b.build()
        self.assertFalse([i for i in p["classes"] if i["status"] == "modeled"])
        self.assertFalse([i for i in p["imports"] if i["link"] == "modeled"])


class Check(unittest.TestCase):
    def test_committed_profile_passes(self):
        d = ck.committed()
        self.assertEqual(ck.check(d["profile"], d["graph"], d["samples"]), [])

    def test_negative_vectors_all_fail(self):
        self.assertEqual(ck.run_vectors(), 0)


class StripTlv(unittest.TestCase):
    def test_clears_flag_and_sections_only(self):
        import samples as s
        g = c.gen()
        e = s.exe(g)
        flag = bytearray(s.set_section_type(e, b"__data", s.S_THREAD_LOCAL_VARIABLES))
        struct.pack_into("<I", flag, 24, struct.unpack_from("<I", flag, 24)[0] | c.MH_HAS_TLV_DESCRIPTORS)
        self.assertNotEqual(bytes(flag), e)
        self.assertEqual(c.strip_tlv(bytes(flag)), e)


if __name__ == "__main__":
    unittest.main()
