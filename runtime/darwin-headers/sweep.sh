#!/bin/bash
# Run the pinned I03 launcher in a scratch checkout. Preserve all raw evidence.
set -euo pipefail
cd "$(dirname "$0")/../.."
pin=3010a01e763a7d060eab74551c2f4cd50710477c
out=$(realpath -m "${1:?pass a fresh results directory}")
mkdir -p "$out"
test ! -e "$out/inventory.json"
repo=$(mktemp -d)
trap 'rm -rf "$repo"' EXIT
dir=research/apple-oss-userland
git archive "$pin" "$dir" | tar -x -C "$repo"
git archive HEAD policy runtime/libsystem_kernel runtime/libsystem/harness spec/arm64 | tar -x -C "$repo"
cp -R runtime/darwin-headers "$repo/runtime/"
python3 runtime/darwin-headers/generate.py "$repo/generated"
# I03 has no extra flags switch. Insert only include paths and per-unit flags.
python3 - "$repo/$dir/sweep.py" <<'PY'
from pathlib import Path
import sys
p = Path(sys.argv[1])
s = p.read_text()
def insert(old, new):
    global s
    assert s.count(old) == 1
    s = s.replace(old, new)
insert('def units(lib, src):', '''
headers = os.path.join(REPO, 'runtime/darwin-headers')
with open(os.path.join(headers, 'flags.json')) as flags:
    profiles = json.load(flags)['releases']
options = {}

def units(lib, src):
    profile = profiles[lib['tag']]
    options[lib['name']] = (profile['flags'], {}, profile.get('glob', []))
''')
insert('out += pr.sources(pr.target(t))', '''
            for path in pr.sources(pr.target(t)):
                out.append(path)
                options[lib['name']][1].setdefault(path, profile.get('targets', {}).get(t, []))''')
insert('cmd = [CC, "--target="', '''common, targets, glob_flags = options[name]
    cmd = [CC, "-isystem", headers, "-isystem", os.path.join(REPO, "generated"),
           *common, *targets.get(rel, glob_flags), "--target="''')
p.write_text(s)
PY
i="$repo/$dir"
"$i/sweep.sh" "$out" --jobs "${JOBS:-4}"
test -s "$out/inventory.json"
grep "^RESULT PASS " "$out/logs/l04.log"
runtime/darwin-headers/check.sh "$out/sdk/usr/include"
python3 "$i/sweep_table.py" table "$out" "$out/table.json" "$out/table.md"
python3 "$i/sweep_table.py" verify "$out" "$out/table.json"
python3 runtime/darwin-headers/results.py "$out" "$i/sweep_table.py"
