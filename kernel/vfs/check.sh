#!/bin/sh
# F01 check: format, lint, host tests (scenario replay against the reference Mac capture,
# limits, negative cases), the bare-metal build, and the pinned hashes of the frozen vectors.
# Run from anywhere. Mutation controls are separate: python3 mutants.py
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
# The Darwin capture and the scenario it answers must be the ones recorded in evidence/capture.md.
python3 -I - <<'PY'
import hashlib
pins = {"vectors/ops.txt": "9047f24b3a14a7a45d171fec01e0b55de9ac6b782c574192992da317e7753af2",
        "vectors/darwin.out": "31483b05b99216d94114c95b571f555af8c33ece441eda4dea6e5acf1a852975",
        "tools/host_model.py": "819bf45e0d4b17a763a24930b954733ee4733cb43d7bdafc3fa931ed55a09816",
        "tools/stat_layout.py": "94f85f819b4ccc16760072260c842eaca3a7db173f92f2a455270724e0ed5445"}
for path, want in pins.items():
    got = hashlib.sha256(open(path, "rb").read()).hexdigest()
    assert got == want, f"{path}: {got} is not the captured {want}"
    assert want in open("evidence/capture.md").read(), f"{path} pin missing from capture.md"
print(f"{len(pins)} vector hashes match evidence/capture.md")
PY
echo "F01 check: pass"
