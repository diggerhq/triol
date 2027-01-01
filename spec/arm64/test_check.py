"""Positive and negative coverage for the A02 checker: python3 -m unittest -v spec/arm64/test_check.py"""
import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check  # noqa: E402
from decode import decode, DecodeError  # noqa: E402


class Base(unittest.TestCase):
    def setUp(self):
        self.sheet = check.load("facts.json")
        self.sources = check.load("sources.json")
        self.vectors = check.load("vectors.json")
        self.sites = check.load("callsite.json")
        with open(os.path.join(check.ROOT, "docs", "contracts.md"), encoding="utf-8") as f:
            self.contracts = f.read()

    def fact(self, sheet, fid):
        return next(f for f in sheet["facts"] if f["id"] == fid)

    def run_all(self, sheet=None, vectors=None, sites=None, contracts=None):
        sheet = sheet or self.sheet
        ids, by_key = check.validate_sheet(sheet, self.sources)
        check.check_synthetic_anchors(sheet, contracts or self.contracts)
        check.check_vectors(sheet, ids, by_key, vectors or self.vectors)
        check.check_callsites(sheet, by_key, sites or self.sites)


class Positive(Base):
    def test_committed_sheet_passes(self):
        self.run_all()

    def test_v0_contract_matches_published_numbers(self):
        _, by_key = check.validate_sheet(self.sheet, self.sources)
        for key in ("bsd.nr.exit", "bsd.nr.write", "bsd.nr.getpid", "bsd.svc_imm", "bsd.nr_reg"):
            self.assertEqual(check.value(by_key, key, "macos"), check.value(by_key, key, "tirol-v0"), key)

    def test_decoder_known_words(self):
        self.assertEqual(decode(0xD4001001), {"op": "svc", "imm": 0x80})
        self.assertEqual(decode(0x92800370)["value"], -28)
        self.assertEqual(decode(0x54000042), {"op": "b.cond", "cond": "hs", "offset": 8})
        self.assertEqual(decode(0x54FFFFE3), {"op": "b.cond", "cond": "lo", "offset": -4})


class Negative(Base):
    def assertRejects(self, **kw):
        with self.assertRaises(check.SheetError):
            self.run_all(**kw)

    def test_unversioned_sheet(self):
        s = copy.deepcopy(self.sheet); del s["v"]
        self.assertRejects(sheet=s)

    def test_unknown_target(self):
        s = copy.deepcopy(self.sheet); s["target"]["cpu_subtype"] = "arm64e"
        self.assertRejects(sheet=s)

    def test_missing_reference_os_reason(self):
        s = copy.deepcopy(self.sheet); s["target"]["reference_os_status"] = ""
        self.assertRejects(sheet=s)

    def test_conflicting_published_values(self):
        s = copy.deepcopy(self.sheet)
        dup = copy.deepcopy(self.fact(s, "bsd.nr.write")); dup["id"] = "bsd.nr.write.bis"; dup["value"] = 3
        s["facts"].append(dup)
        self.assertRejects(sheet=s)

    def test_duplicate_id(self):
        s = copy.deepcopy(self.sheet); s["facts"].append(copy.deepcopy(s["facts"][0]))
        self.assertRejects(sheet=s)

    def test_undeclared_synthetic_divergence(self):
        s = copy.deepcopy(self.sheet); self.fact(s, "syn.getpid")["value"] = 39
        self.assertRejects(sheet=s)

    def test_unsettled_without_question(self):
        s = copy.deepcopy(self.sheet); del self.fact(s, "bsd.unsup.sys_invalid")["question"]
        self.assertRejects(sheet=s)

    def test_observation_without_artifact(self):
        s = copy.deepcopy(self.sheet)
        f = self.fact(s, "image.static_runs"); f["status"] = "settled"; f["value"] = True
        self.assertRejects(sheet=s)

    def test_missing_revision(self):
        s = copy.deepcopy(self.sheet); del self.fact(s, "errno.EBADF")["rev"]
        self.assertRejects(sheet=s)

    def test_unpinned_source_file(self):
        s = copy.deepcopy(self.sheet); self.fact(s, "errno.EBADF")["source"]["doc"] = "xnu:bsd/sys/errno_other.h"
        self.assertRejects(sheet=s)

    def test_fact_revision_mismatch(self):
        s = copy.deepcopy(self.sheet); self.fact(s, "errno.EBADF")["source"]["revision"] = "xnu-main"
        self.assertRejects(sheet=s)

    def test_fact_license_missing(self):
        s = copy.deepcopy(self.sheet); del self.fact(s, "errno.EBADF")["source"]["license"]
        self.assertRejects(sheet=s)

    def test_wrong_errno_breaks_vector(self):
        s = copy.deepcopy(self.sheet); self.fact(s, "errno.EBADF")["value"] = 8
        self.assertRejects(sheet=s)

    def test_linux_enosys_breaks_vectors(self):
        s = copy.deepcopy(self.sheet); self.fact(s, "errno.ENOSYS")["value"] = 38
        self.assertRejects(sheet=s)

    def test_vector_expectation_tampered(self):
        v = copy.deepcopy(self.vectors); v["vectors"][4]["expect"]["macos"]["c"] = 0
        self.assertRejects(vectors=v)

    def test_too_few_error_vectors(self):
        v = copy.deepcopy(self.vectors); v["vectors"] = [x for x in v["vectors"] if x["kind"] == "success"]
        self.assertRejects(vectors=v)

    def test_vector_cites_unknown_fact(self):
        v = copy.deepcopy(self.vectors); v["vectors"][0]["facts"].append("nope")
        self.assertRejects(vectors=v)

    def test_flipped_callsite_byte(self):
        c = copy.deepcopy(self.sites); c["sites"][0]["words"][0] = "d28000b0"  # mov x16,#5
        self.assertRejects(sites=c)

    def test_branch_on_wrong_flag(self):
        c = copy.deepcopy(self.sites)
        c["sites"][0]["words"][4] = "54000040"  # b.eq
        c["sites"][0]["expect"][4]["cond"] = "eq"
        self.assertRejects(sites=c)

    def test_synthetic_anchor_missing_from_contract(self):
        self.assertRejects(contracts=self.contracts.replace("getpid 20", "getpid 39"))

    def test_decoder_rejects_unknown(self):
        with self.assertRaises(DecodeError):
            decode(0xAA0103E0)  # mov x0, x1 (ORR) is outside the subset
        with self.assertRaises(DecodeError):
            decode(1 << 32)


if __name__ == "__main__":
    unittest.main()
