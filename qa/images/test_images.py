"""B04 unit tests: the catalogue is self-consistent, the model is independent of the mapping
layer, and the harness fails on broken adapters (negative controls). Run from qa/:

    python3 -m unittest -v images.test_images
"""

import json
import os
import stat
import sys
import tempfile
import unittest

from . import envelopes, model, run


def fake_adapter(tmp, rule):
    """A stand-in parser in test configuration only. `rule` is Python source deciding the
    expect object from `b` (bytes) using the B04 model; used to prove the harness can fail."""
    p = os.path.join(tmp, "fake_adapter.py")
    with open(p, "w") as f:
        f.write(f"""#!{sys.executable}
import json, sys
sys.path.insert(0, {os.path.dirname(os.path.dirname(os.path.abspath(__file__)))!r})
from images import model
for path in sys.argv[1:]:
    b = open(path, 'rb').read()
    j = model.judge(b)
    v = model.verdict(j)
    e = {{"ok": model.plan_json(j["plan"])}} if v == "ok" else {{"err": sorted(model.CATEGORY_TO_A05[v])[0]}}
{rule}
    print(json.dumps({{"v": 0, "file": path, "size": len(b), "expect": e}}))
""")
    os.chmod(p, os.stat(p).st_mode | stat.S_IEXEC)
    return p


class Catalogue(unittest.TestCase):
    def test_self_consistent(self):
        self.assertEqual(envelopes.check_cases(), [])

    def test_names_unique_and_required_categories_present(self):
        cs = envelopes.cases()
        self.assertEqual(len({c["name"] for c in cs}), len(cs))
        have = {c["verdict"] for c in cs}
        for need in ("SEG_ALIGN", "CMD_SIZE", "CMD_ALIGN", "CMD_TRUNCATED", "CMDS_PAST_EOF", "OVERLAP",
                     "UNSUPPORTED_CMD", "ENTRY", "PERM_WX", "LIMIT_BYTES", "LIMIT_SEGMENTS"):
            self.assertIn(need, have)
        self.assertTrue(set(model.CATEGORY_TO_A05) >= have - {"ok"})

    def test_valid_cases_have_complete_maps(self):
        for c in envelopes.cases():
            if c["verdict"] == "ok":
                j = model.judge(c["bytes"])
                pages = sum(int(s["memory_size"], 16) for s in c["plan"]["segments"]) // model.PAGE
                self.assertEqual(len(j["map"]), pages, c["name"])
                for pg in j["map"]:
                    self.assertEqual(pg["file_bytes"] + pg["zero_bytes"], model.PAGE)

    def test_rounding_never_widens_an_accepted_declaration(self):
        for c in envelopes.cases():
            j = model.judge(c["bytes"])
            if j["plan"]:
                declared = sum(s["memory_size"] for s in j["plan"]["segments"])
                self.assertEqual(len(j["map"]) * model.PAGE, declared, c["name"])

    def test_rounding_overlap_is_found_by_mapping_layer_alone(self):
        rounds = [c for c in envelopes.cases() if c["name"].startswith("round-")]
        self.assertGreaterEqual(len(rounds), 3)
        self.assertIn("OVERLAP", {envelopes.mapping_only(c["bytes"]) for c in rounds})
        for c in rounds:
            self.assertEqual(c["verdict"], "SEG_ALIGN")


class Harness(unittest.TestCase):
    def _run(self, rule):
        with tempfile.TemporaryDirectory() as tmp:
            ad = fake_adapter(tmp, rule)
            log, rows = run.Log(), []
            run.check_catalogue(ad, tmp, log, rows)
            stats = run.fuzz(ad, tmp, log, seeds=1, per_seed=150, outdir=tmp)
            return log, stats

    def test_control_model_as_adapter_passes(self):
        log, stats = self._run("")
        self.assertEqual(log.failures, [])
        self.assertEqual(stats["disagreements"], 0)

    def test_negative_accepts_unaligned(self):
        log, _ = self._run("    if v == 'SEG_ALIGN': e = {'ok': {}}")
        self.assertTrue(any("align-va: a05 ACCEPTED" in f for f in log.failures), log.failures)

    def test_negative_ignores_overlap(self):
        log, _ = self._run("    if v == 'OVERLAP': e = {'ok': {}}")
        self.assertTrue(any("overlap-one-page: a05 ACCEPTED" in f for f in log.failures))

    def test_negative_wrong_plan(self):
        log, _ = self._run("    if 'ok' in e: e['ok']['segments'][0]['file_size'] = '0'")
        self.assertTrue(any("min-text: a05" in f and "stated plan" in f for f in log.failures))

    def test_negative_fuzz_finds_and_minimizes(self):
        # accept anything with cmdsize of the thread wrong: the fuzzer must find and minimize it
        log, stats = self._run("    if v == 'CMD_SIZE': e = {'ok': {}}")
        self.assertGreater(stats["disagreements"], 0)
        self.assertTrue(any(f.startswith("fuzz seed") and "minimized" in f for f in log.failures))

    def test_negative_wrong_category(self):
        log, _ = self._run("    if v == 'ENTRY': e = {'err': 'Range'}")
        self.assertTrue(any("entry-unaligned: a05 rejected with Range" in f for f in log.failures))


if __name__ == "__main__":
    unittest.main()
