#!/bin/sh
# K08 check: format, lint, host tests, independently signed binaries, bare-metal build.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
real="$(mktemp -d)"
trap 'rm -rf "$real"' EXIT

# SHA reference vectors from python3 hashlib (lengths 0..299).
python3 -I -c '
import hashlib
for n in range(300):
    d = bytes((i * 7 + 3) % 256 for i in range(n))
    print(n, hashlib.sha1(d).hexdigest(), hashlib.sha256(d).hexdigest(), hashlib.sha384(d).hexdigest())' > "$real/sha.txt"
export SHA_REF="$real/sha.txt"

llvm-mc -triple arm64-apple-macos14 -filetype=obj fixtures/exit0.s -o "$real/exit0.o"
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -e _main -adhoc_codesign "$real/exit0.o" -o "$real/lld"
export K08_REAL_DIR="$real"
if [ -z "${K08_DEVID:-}" ]; then
  curl -fsSL --retry 2 -o "$real/gh.zip" https://github.com/cli/cli/releases/download/v2.108.0/gh_2.108.0_macOS_arm64.zip
  echo "1d64e18a3b08c9c22109179b4c7e71efee59851afdcf36a67f0dbedbb77dc509  $real/gh.zip" | sha256sum -c -
  python3 -I -c 'import zipfile,sys
with zipfile.ZipFile(sys.argv[1]) as z:
    open(sys.argv[2],"wb").write(z.read("gh_2.108.0_macOS_arm64/bin/gh"))' "$real/gh.zip" "$real/devid"
  export K08_DEVID="$real/devid"
else
  cp "$K08_DEVID" "$real/devid"
  export K08_DEVID="$real/devid"
fi
python3 -I tools/independent.py "$real/lld" > "$real/independent.jsonl"
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release
G="--locked --manifest-path guest/Cargo.toml --target aarch64-unknown-none-softfloat --release"
cargo fmt --manifest-path guest/Cargo.toml --check
cargo clippy $G -- -D warnings
python3 -I tools/independent.py "$real/lld" "$real/devid" "$real/xml" "$real/der" "$real/both" > "$real/index"
python3 -I - "$real" <<'PY'
import json, pathlib, struct, sys
root = pathlib.Path(sys.argv[1])
with (root / "guest.bin").open("wb") as out:
    for item in map(json.loads, (root / "index").read_text().splitlines()):
        name = item["file"].encode()
        data = (root / item["file"]).read_bytes()
        out.write(bytes([len(name)]) + name + struct.pack("<I", len(data)))
        out.write(data)
PY
K08_GUEST_BLOB="$real/guest.bin" cargo build $G
timeout 120 qemu-system-aarch64 -M virt -accel tcg -cpu max -m 512 -nographic -monitor none \
  -semihosting-config enable=on,target=native \
  -kernel "$CARGO_TARGET_DIR/aarch64-unknown-none-softfloat/release/tirol-codesign-guest" > "$real/uart" || { cat "$real/uart"; exit 1; }
cat "$real/uart"
python3 -I - "$real" <<'PY'
import json, pathlib, sys
root = pathlib.Path(sys.argv[1])
lines = (root / "uart").read_text().splitlines()
index = list(map(json.loads, (root / "index").read_text().splitlines()))
if len(lines) != 6 or lines[-1] != "K08 guest: 5 binaries pass":
    sys.exit("incomplete guest run")
for item, line in zip(index, lines):
    prefix = "K08 guest: {file} cdhash={cdhash} pages={code_slots} ".format(**item)
    if not item["pages_ok"] or not line.startswith(prefix) or " flip=kill:9:CODESIGNING:2 " not in line:
        sys.exit(f"guest mismatch: {line} vs {item}")
PY
