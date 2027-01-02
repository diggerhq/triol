#!/usr/bin/env bash
# Host-only K11/F06 control. Never edit the checkout's kernel.
set -euo pipefail
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
echo "Control workspace: $tmp"
git archive HEAD kernel/{spawn,vfs,process} | tar -x -C "$tmp"
k=$tmp/kernel/spawn
cat integration/spawn-guest/actions.rs >> "$k/f06/tests/f06.rs"
test_case() {
  cargo test --locked --offline --manifest-path "$k/f06/Cargo.toml" --test f06 "$@"
}
test_case k11_
python3 - "$k/src/lib.rs" <<'PY'
import pathlib, sys
source = pathlib.Path(sys.argv[1])
code = source.read_text()
anchor = 'acts[..actions.len()].copy_from_slice(actions);'
if code.count(anchor) != 1:
    sys.exit("K11 mutation site changed")
source.write_text(code.replace(anchor, anchor + '\n        acts[..actions.len()].reverse();'))
PY
if test_case k11_open_dup_close -- --exact >"$tmp/mutant.log" 2>&1; then
  echo "reverse-order mutant survived" >&2
  exit 1
fi
cat "$tmp/mutant.log"
grep -Fq 'open_dup_close must create a child: Errno(EBADF)' "$tmp/mutant.log"
echo "k11_open_dup_close rejected reverse order (host only)"
