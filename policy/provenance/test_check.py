#!/usr/bin/env python3
"""Tests for the A11 provenance check. Run: python3 policy/provenance/test_check.py -v"""

import copy
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check  # noqa: E402

REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
VEC = os.path.join(HERE, "vectors")


def load(name):
    with open(os.path.join(VEC, name), encoding="utf-8") as f:
        return json.load(f)


def run_tree(records, files, policy=None):
    """Check `records` against a temporary tree holding `files` {path: bytes}."""
    pol = policy or check.load_policy()
    with tempfile.TemporaryDirectory() as tmp:
        man = os.path.join(tmp, "manifest.json")
        with open(man, "w", encoding="utf-8") as f:
            json.dump({"v": 0, "records": records}, f)
        for rel, data in files.items():
            full = os.path.join(tmp, rel)
            os.makedirs(os.path.dirname(full), exist_ok=True)
            with open(full, "wb") as f:
                f.write(data)
        res = check.Result()
        check.check_tree(tmp, list(files), pol, [(man, "")], res)
        return res


def codes(res, rid=None):
    return {e["code"] for e in res.errors if rid is None or e["where"].endswith("#" + rid)}


def git(root, *args):
    subprocess.run(["git", "-C", root, *args], check=True, capture_output=True,
                   env={**os.environ, "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@t",
                        "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@t"})


def unsettled():
    """Policy as it was before the owner approved the allowlist (2027-01-01)."""
    pol = check.load_policy()
    pol["third_party_licenses"]["status"] = "proposed"
    return pol


class Vectors(unittest.TestCase):
    def test_allowed_manifest_passes(self):
        doc = load("allowed.json")
        files = {p: check.file_bytes(s) for p, s in doc["files"].items()}
        res = run_tree(doc["records"], files)
        self.assertEqual(res.errors, [])
        self.assertEqual(res.records, len(doc["records"]))

    def test_each_forbidden_record_fails_with_its_code(self):
        for rec in load("forbidden.json")["records"]:
            with self.subTest(rec["id"]):
                res = run_tree([rec], {}, unsettled() if rec["expect"] == "POLICY_UNSETTLED" else None)
                self.assertIn(rec["expect"], codes(res, rec["id"]), res.errors)

    def test_forbidden_files_fail_with_their_code(self):
        allowed = load("allowed.json")["records"]
        for case in load("forbidden.json")["files_expect"]:
            with self.subTest(case["name"]):
                res = run_tree(allowed, {case["path"]: check.file_bytes(case)})
                self.assertIn(case["expect"], codes(res), res.errors)

    def test_cli_exit_codes(self):
        with redirect_stdout(io.StringIO()):
            self.assertEqual(check.main(["--manifest", os.path.join(VEC, "allowed.json")]), 0)
            self.assertEqual(check.main(["--manifest", os.path.join(VEC, "forbidden.json")]), 1)


class Rules(unittest.TestCase):
    def base(self):
        return copy.deepcopy(load("allowed.json")["records"][0])

    def test_permissive_import_passes_only_once_owner_approves_allowlist(self):
        rec = copy.deepcopy([r for r in load("forbidden.json")["records"]
                             if r["id"] == "f-mit-allowlist-unsettled"][0])
        self.assertIn("POLICY_UNSETTLED", codes(run_tree([rec], {}, unsettled())))
        pol = check.load_policy()
        self.assertEqual(pol["third_party_licenses"]["status"], "approved")
        self.assertEqual(run_tree([rec], {}, pol).errors, [])
        # Owner decision 2027-01-01: any open-source licence, copyleft and APSL included.
        for lic in ("APSL-2.0", "GPL-3.0-or-later", "LGPL-2.1-only", "MPL-2.0",
                    "MIT OR GPL-2.0-only", "MIT AND GPL-2.0-only"):
            rec["license"] = lic
            self.assertEqual(run_tree([rec], {}, pol).errors, [], lic)
        rec["license"] = "LicenseRef-Vendor-EULA"
        self.assertIn("LICENSE_ESCALATE", codes(run_tree([rec], {}, pol)))
        rec["license"] = "MIT AND LicenseRef-Vendor-EULA"
        self.assertIn("LICENSE_ESCALATE", codes(run_tree([rec], {}, pol)))
        rec["license"] = "SSPL-1.0"
        self.assertIn("LICENSE_NOT_ALLOWED", codes(run_tree([rec], {}, pol)))

    def test_glob(self):
        rx = check.glob_to_regex("kernel/**")
        self.assertTrue(rx.match("kernel/boot/src/main.rs"))
        self.assertFalse(rx.match("kernelx/a"))
        rx = check.glob_to_regex("*.md")
        self.assertTrue(rx.match("README.md"))
        self.assertFalse(rx.match("docs/a.md"))
        self.assertTrue(check.glob_to_regex("a/**/b.rs").match("a/b.rs"))

    def test_markers_are_not_stored_literally(self):
        pol = check.load_policy()
        for root, _, names in os.walk(HERE):
            for n in names:
                with open(os.path.join(root, n), "rb") as f:
                    data = f.read()
                for mid, marker in pol["_markers"]:
                    self.assertNotIn(marker, data, f"{n} contains marker {mid}")

    def test_marker_in_original_file_fails(self):
        rec = self.base()
        data = b"// " + dict(check.load_policy()["_markers"])["apsl-name"]
        self.assertIn("FORBIDDEN_MARKER", codes(run_tree([rec], {"kernel/x/a.rs": data})))


class Repository(unittest.TestCase):
    """The CI gate: unknown provenance in the repository fails."""

    def test_current_tree_passes(self):
        res = check.Result()
        tracked = check.git_files(REPO)
        check.check_tree(REPO, tracked, check.load_policy(),
                         check.repo_manifests(REPO, tracked), res)
        self.assertEqual(res.errors, [])

    def make_repo(self, tmp):
        shutil.copytree(HERE, os.path.join(tmp, "policy", "provenance"),
                        ignore=shutil.ignore_patterns("__pycache__"))
        os.makedirs(os.path.join(tmp, "kernel"))
        with open(os.path.join(tmp, "kernel", "a.rs"), "w") as f:
            f.write("// original\n")
        git(tmp, "init", "-q")
        git(tmp, "add", "-A")
        git(tmp, "commit", "-qm", "base")

    def cli(self, tmp, *args):
        with redirect_stdout(io.StringIO()) as out:
            rc = check.main([*args, "--root", tmp])
        return rc, out.getvalue()

    def test_added_file_without_provenance_fails_then_sidecar_fixes_it(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.make_repo(tmp)
            self.assertEqual(self.cli(tmp, "--repo")[0], 0)
            os.makedirs(os.path.join(tmp, "vendor"))
            with open(os.path.join(tmp, "vendor", "lib.c"), "w") as f:
                f.write("int f(void) { return 1; }\n")
            git(tmp, "add", "-A")
            git(tmp, "commit", "-qm", "add vendor")
            rc, out = self.cli(tmp, "--added", "HEAD~1")
            self.assertEqual(rc, 1)
            self.assertIn("UNCOVERED vendor/lib.c", out)
            self.assertEqual(self.cli(tmp, "--repo")[0], 1)

            side = copy.deepcopy(load("allowed.json")["records"][0])
            side.update(id="vendor-original", paths=["**"], lane="original-support")
            with open(os.path.join(tmp, "vendor", "PROVENANCE.json"), "w") as f:
                json.dump({"v": 0, "records": [side]}, f)
            git(tmp, "add", "-A")
            git(tmp, "commit", "-qm", "record provenance")
            self.assertEqual(self.cli(tmp, "--added", "HEAD~2")[0], 0)
            self.assertEqual(self.cli(tmp, "--repo")[0], 0)

            # A sidecar cannot claim files outside its own directory.
            side["paths"] = ["../kernel/**"]
            with open(os.path.join(tmp, "vendor", "PROVENANCE.json"), "w") as f:
                json.dump({"v": 0, "records": [side]}, f)
            git(tmp, "commit", "-qam", "escape")
            rc, out = self.cli(tmp, "--repo")
            self.assertEqual(rc, 1)
            self.assertIn("BAD_VALUE", out)

    def test_sidecar_in_other_dir_does_not_cover_neighbour(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.make_repo(tmp)
            side = copy.deepcopy(load("allowed.json")["records"][0])
            side.update(id="a-only", paths=["**"])
            for d in ("a", "b"):
                os.makedirs(os.path.join(tmp, d))
                with open(os.path.join(tmp, d, "x.rs"), "w") as f:
                    f.write("//\n")
            with open(os.path.join(tmp, "a", "PROVENANCE.json"), "w") as f:
                json.dump({"v": 0, "records": [side]}, f)
            git(tmp, "add", "-A")
            git(tmp, "commit", "-qm", "two dirs")
            rc, out = self.cli(tmp, "--repo")
            self.assertEqual(rc, 1)
            self.assertIn("UNCOVERED b/x.rs", out)
            self.assertNotIn("a/x.rs", out)


if __name__ == "__main__":
    unittest.main()
