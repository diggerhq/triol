#!/bin/sh
# U09 frameworks/AppKit/pasteboard: fmt, clippy, host tests, aarch64 no_std
# build, independent vector model, planted bugs. Offline; Rust 1.90.0 with the
# aarch64-unknown-none-softfloat target and Python 3.10+.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
echo "== rustc: $(rustc --version)"
echo "== fmt";      cargo fmt --check
echo "== clippy";   cargo clippy --offline --all-targets -q -- -D warnings
echo "== tests";    cargo test --offline -q -- --test-threads=1 2>&1 | grep -E '^(test result|running)'
echo "== aarch64";  cargo build --offline -q --lib --target aarch64-unknown-none-softfloat && echo ok
echo "== model";    python3 -I vectors/model.py --check
echo "== vectors";  sha256sum vectors/*.tsv
# Every T0 what named in the table is a valid token and appears in src/.
echo "== entry points"
python3 -I - <<'PY'
import re, pathlib
rows = [l.split("\t") for l in pathlib.Path("vectors/entry_points.tsv").read_text().splitlines()[1:]]
src = "".join(p.read_text() for p in pathlib.Path("src").glob("*.rs"))
bad = 0
for r in rows:
    assert len(r) == 4 and r[1] in ("implemented", "partial", "unsupported"), r
    w = r[3]
    if r[1] == "unsupported" and w == "-":
        print("unsupported without a trap", r); bad += 1
    if w == "-":
        continue
    tok = w.replace("<kind>", "")
    if not re.fullmatch(r"[0-9a-z_]{1,32}", tok.rstrip("_") or "x") or f'"{tok}' not in src:
        print("bad what", r); bad += 1
counts = {s: sum(r[1] == s for r in rows) for s in ("implemented", "partial", "unsupported")}
print("entry points:", len(rows), counts)
raise SystemExit(bad)
PY
echo "== mutants";  python3 -I mutants.py | tail -1
echo "U09 CHECK PASS"
