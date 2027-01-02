#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
pin=5520bf317a9f9a7a8678dd558ec952ae3ade2664
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
if ! git cat-file -e "$pin^{commit}" 2>/dev/null; then
    git fetch --no-tags --depth=1 origin "$pin"
fi
echo "Y02 $pin"
rustc -V
python3 -V
git archive "$pin" system/prefs runtime/mig kernel/mach kernel/memory | tar -x -C "$work"
mkdir -p "$work/qa/prefs"
cp qa/prefs/{Cargo.toml,preferences.rs,vector.json} "$work/qa/prefs/"
export QA_HOME="$work/home"
unset CARGO_TARGET_DIR
cd "$work/qa/prefs"
if [[ ${1:-} == --ns-repro ]]; then
    cargo test --offline --quiet --test preferences \
        named_cf_domains_cannot_supply_ns_precedence -- --exact --ignored --format=pretty
    exit
fi
cargo test --offline --quiet -- --test-threads=1 --format=pretty
python3 -I - <<'PY'
import json, os, pathlib, plistlib
vector = json.loads(pathlib.Path("vector.json").read_text(encoding="utf-8"))
data = (pathlib.Path(os.environ["QA_HOME"]) / "Library/Preferences/org.tirol.qa.plist").read_bytes()
assert data.startswith(vector["format"].encode("ascii"))
decoded = plistlib.loads(data)
assert decoded == vector["dictionary"] and decoded["flag"] is True
print("plistlib: binary dictionary matches")
PY

# Only mutate a second disposable copy, with a fresh target directory.
cd "$work"
mkdir mutant
cp -R kernel runtime system mutant/
mkdir -p mutant/qa/prefs
cp qa/prefs/{Cargo.toml,preferences.rs,vector.json} mutant/qa/prefs/
cd mutant/qa/prefs
python3 -I - <<'PY'
from pathlib import Path
p = Path("../../system/prefs/src/domain.rs")
s = p.read_text()
old = "for user in [User::Current, User::Any]"
assert s.count(old) == 1
p.write_text(s.replace(old, "for user in [User::Any, User::Current]"))
PY
case_name=current_user_global_beats_any_user_app
if cargo test --offline --quiet --target-dir "$work/negative" --test preferences \
    "$case_name" -- --exact --format=pretty > mutant.log 2>&1; then
    echo 'mutant survived' >&2
    exit 1
fi
trap 'cat mutant.log' ERR
grep -F "test $case_name ... FAILED" mutant.log
grep -F 'current global must beat any-user app' mutant.log
grep -F 'left: Ok(Some(Int(4)))' mutant.log
grep -F "right: Ok(Some(Int(3)))" mutant.log
echo 'PASS: caught any-user-first mutant'
