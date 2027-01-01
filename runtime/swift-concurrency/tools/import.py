#!/usr/bin/env python3
"""Tirol L16-1: bring the Swift Concurrency runtime in through I01.

usage: import.py SPEC SWIFT_CHECKOUT DEST_REL [--policy-stub] [--json]

1. SWIFT_CHECKOUT must be at the spec's revision. The spec's `paths` are taken
   from that commit with `git archive` (not the work tree, so a build-time
   Resync or local edit cannot leak in) into a staging directory.
2. I01 (`policy/imports/imports.py import SPEC --source STAGE --dest DEST_REL`)
   scans and writes DEST_REL (relative to the repo root; keep it git-ignored).
3. Runtime-exception gate: every file whose header grants the Runtime Library
   Exception, and LICENSE.txt, must come out of I01 as exactly
   `Apache-2.0 WITH Swift-exception`. A spec that drops the exception is
   rejected here (I01 alone would label those files plain Apache-2.0 from
   LICENSE.txt's Apache text; see README "I01 gaps").

--policy-stub runs I01 with A11's allowlist extended in memory by
`Apache-2.0 WITH Swift-exception`. STUB: the committed policy
(policy/provenance/policy.json) does not list it yet, so without the flag the
import fails LICENSE_NOT_ALLOWED. Only the coordinator can change the policy.

Exit 0 pass, 1 fail. Prints one JSON object with --json.
"""
import io
import json
import os
import subprocess
import sys
import tarfile
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
EXC = "Apache-2.0 WITH Swift-exception"
GRANT = b"with runtime library exception"


def stage(spec, checkout, into):
    head = subprocess.run(["git", "-C", checkout, "rev-parse", "HEAD"], capture_output=True,
                          text=True, check=True).stdout.strip()
    if head != spec["revision"]:
        raise SystemExit(f"PIN MISMATCH: {checkout} at {head}, spec wants {spec['revision']}")
    tar = subprocess.run(["git", "-C", checkout, "archive", "--format=tar", spec["revision"],
                          "--", *spec["paths"]], capture_output=True, check=True).stdout
    with tarfile.open(fileobj=io.BytesIO(tar)) as t:
        t.extractall(into, filter="data")


def gate(dest):
    """Files granting the exception must carry it in I01's per-file record."""
    with open(os.path.join(dest, "SPDX.json"), encoding="utf-8") as f:
        report = json.load(f)
    errors = []
    for e in report["files"]:
        with open(os.path.join(dest, e["path"]), "rb") as f:
            head = f.read(4096).lower()
        grants = GRANT in head or e["path"] == "LICENSE.txt"
        if grants and e["license"] != EXC:
            errors.append({"code": "MISSING_RUNTIME_EXCEPTION", "file": e["path"],
                           "msg": f"header grants the Runtime Library Exception, I01 recorded "
                                  f"{e['license']!r}"})
    return report, errors


def main(argv):
    args = [a for a in argv if not a.startswith("--")]
    flags = {a for a in argv if a.startswith("--")}
    if len(args) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    spec_path, checkout, dest_rel = args
    with open(spec_path, encoding="utf-8") as f:
        spec = json.load(f)
    sys.path.insert(0, os.path.join(REPO, "policy", "imports"))
    import imports as i01  # noqa: E402  (I01, used as is)
    if "--policy-stub" in flags:
        real = i01.a11.load_policy

        def stub_policy(*a, **k):
            pol = real(*a, **k)
            pol["third_party_licenses"]["allowed"].append("Apache-2.0+WITH+Swift-exception")
            return pol
        i01.a11.load_policy = stub_policy
    tmp = tempfile.mkdtemp(prefix="l16-1-import-")
    src = os.path.join(tmp, "src")
    os.makedirs(src)
    stage(spec, checkout, src)
    # I01's own spec reader ignores `paths`/`tag`; they only drive staging here.
    out = io.StringIO()
    old = sys.stdout
    sys.stdout = out
    try:
        rc = i01.main(["--json", "import", spec_path, "--source", src, "--dest", dest_rel])
    finally:
        sys.stdout = old
        subprocess.run(["rm", "-rf", tmp])
    res = json.loads(out.getvalue())
    result = {"i01_ok": rc == 0, "i01_errors": res.get("errors", [])[:5],
              "i01_error_count": len(res.get("errors", [])),
              "policy_stub": "--policy-stub" in flags}
    errors = []
    if rc == 0:
        report, errors = gate(os.path.join(REPO, dest_rel))
        lic = {}
        for e in report["files"]:
            lic[e["license"]] = lic.get(e["license"], 0) + 1
        result.update(files=len(report["files"]), licenses=lic,
                      tree_sha256=report["tree_sha256"], revision=report["revision"])
    result["gate_errors"] = errors[:5]
    result["gate_error_count"] = len(errors)
    result["ok"] = rc == 0 and not errors
    if "--json" in flags:
        print(json.dumps(result, indent=1, sort_keys=True))
    else:
        for e in result["i01_errors"] + result["gate_errors"]:
            print(f"FAIL {e['code']} {e['file']}: {e['msg']}")
        n = result["i01_error_count"] + result["gate_error_count"]
        print("PASS" if result["ok"] else f"FAIL ({n} errors)",
              json.dumps({k: result[k] for k in ("files", "licenses", "tree_sha256")
                          if k in result}, sort_keys=True))
    return 0 if result["ok"] else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
