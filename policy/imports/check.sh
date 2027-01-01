#!/bin/sh
# I01 check: unit tests (positive + negative control) and the vector scans.
# --online also re-imports darlinghq/indium at the pinned commit and compares
# its tree digest with evidence/indium. Needs network; not used in CI.
set -eu
cd "$(dirname "$0")/../.."
python3 policy/imports/test_imports.py
t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
python3 - "$t" <<'PY'
import json, sys
sys.path.insert(0, "policy/imports")
import imports, test_imports as T
for name, want_ok in (("positive.json", True), ("negative.json", False)):
    v = T.vector(name); d = f"{sys.argv[1]}/{name}"
    T.materialize(v["files"], d)
    s = imports.scan_tree(d, imports.walk(d), imports.load_rules(), imports.a11.load_policy(),
                          (), v.get("spec", {}).get("exclude", []))
    for e in s["errors"]:
        print(f"  {name}: {e['code']} {e['file']}")
    ok = not s["errors"]
    print(f"{name}: {'PASS' if ok else 'REJECTED'} (expected {'PASS' if want_ok else 'REJECTED'})")
    assert ok == want_ok
PY
if [ "${1:-}" = "--online" ]; then
  git worktree add -q --detach "$t/repo" HEAD
  python3 policy/imports/imports.py --root "$t/repo" import policy/imports/specs/indium.json
  want=$(python3 -c 'import json;print(json.load(open("policy/imports/evidence/indium/SPDX.indium.json"))["tree_sha256"])')
  got=$(python3 -c 'import json,sys;print(json.load(open(sys.argv[1]))["tree_sha256"])' "$t/repo/third_party/indium/SPDX.json")
  git worktree remove --force "$t/repo"
  [ "$want" = "$got" ] || { echo "indium tree digest $got != evidence $want"; exit 1; }
  echo "indium online import: PASS ($got)"
fi
echo "I01 check: PASS"
