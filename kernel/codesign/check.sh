#!/bin/sh
# K08 check: format, lint, host tests, independently signed binaries, bare-metal build.
# Independent signers used when on PATH: llvm-mc + ld64.lld (linker ad-hoc signature; CI
# has them), rcodesign, ldid. Missing ones print NOT RUN. MUTATE=1 adds the mutation sweep.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
real="$(mktemp -d)"
trap 'rm -rf "$real"' EXIT

# SHA reference vectors from python3 hashlib (lengths 0..299).
python3 -I -c '
import hashlib
for n in range(300):
    d = bytes((i * 7 + 3) % 256 for i in range(n))
    print(n, hashlib.sha1(d).hexdigest(), hashlib.sha256(d).hexdigest(), hashlib.sha384(d).hexdigest())' > "$real/sha.txt"
export SHA_REF="$real/sha.txt"

if command -v llvm-mc >/dev/null && command -v ld64.lld >/dev/null; then
  llvm-mc -triple arm64-apple-macos14 -filetype=obj fixtures/exit0.s -o "$real/exit0.o"
  ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -e _main -adhoc_codesign "$real/exit0.o" -o "$real/lld" 2>/dev/null
  echo "signer ld64.lld: $(ld64.lld --version | head -1)"
  if command -v rcodesign >/dev/null; then
    cp "$real/lld" "$real/rcodesign"
    rcodesign sign --entitlements-xml-file fixtures/entitlements.plist --code-signature-flags runtime "$real/rcodesign" >/dev/null 2>&1
    cp "$real/lld" "$real/rcodesign-sha1"
    rcodesign sign --digest sha1 --digest sha256 "$real/rcodesign-sha1" >/dev/null 2>&1
    echo "signer $(rcodesign --version)"
  else
    echo "signer rcodesign: NOT RUN (not on PATH)"
  fi
  if command -v ldid >/dev/null; then
    cp "$real/lld" "$real/ldid"
    ldid -S "$real/ldid"
    echo "signer ldid: present"
  else
    echo "signer ldid: NOT RUN (not on PATH)"
  fi
  files=$(cd "$real" && ls | grep -v '\.' )
  (cd "$real" && python3 -I "$OLDPWD/tools/independent.py" $files) > "$real/independent.jsonl"
  cat "$real/independent.jsonl"
  export K08_REAL_DIR="$real"
else
  echo "K08 check: real binaries NOT RUN (no llvm-mc / ld64.lld)"
fi

# Developer-ID sample: GitHub CLI 2.108.0 macOS arm64 (MIT), fetched and pinned, never in Git.
devid_url=https://github.com/cli/cli/releases/download/v2.108.0/gh_2.108.0_macOS_arm64.zip
devid_zip=1d64e18a3b08c9c22109179b4c7e71efee59851afdcf36a67f0dbedbb77dc509
if [ -z "${K08_DEVID:-}" ] && command -v curl >/dev/null && command -v unzip >/dev/null &&
   curl -fsSL --retry 3 -o "$real/devid.zip" "$devid_url" &&
   echo "$devid_zip  $real/devid.zip" | sha256sum -c --quiet; then
  unzip -q -d "$real/devid.d" "$real/devid.zip" gh_2.108.0_macOS_arm64/bin/gh
  export K08_DEVID="$real/devid.d/gh_2.108.0_macOS_arm64/bin/gh"
fi
if [ -n "${K08_DEVID:-}" ]; then echo "Developer-ID sample: $K08_DEVID"; else echo "Developer-ID sample: NOT RUN (fetch failed)"; fi

cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --test real -q -- --nocapture
cargo test --locked --test devid -q -- --nocapture
cargo build --locked --target aarch64-unknown-none-softfloat

# Guest: the same checks on aarch64 under QEMU virt, against the same signed binaries.
G="--locked --manifest-path guest/Cargo.toml --target aarch64-unknown-none-softfloat --release"
cargo fmt --manifest-path guest/Cargo.toml -- --check
cargo clippy $G -- -D warnings
if [ -n "${K08_REAL_DIR:-}" ] && command -v qemu-system-aarch64 >/dev/null; then
  pack() { python3 -I -c '
import sys, struct
out = b""
for p in sys.argv[2:]:
    d = open(p, "rb").read(); n = p.rsplit("/", 1)[1].encode()
    out += bytes([len(n)]) + n + struct.pack("<I", len(d)) + d
open(sys.argv[1], "wb").write(out)' "$@"; }
  guest() {
    K08_GUEST_BLOB="$1" cargo build -q $G
    timeout 120 qemu-system-aarch64 -M virt -cpu cortex-a57 -m 256 -nographic -monitor none \
      -semihosting-config enable=on,target=native \
      -kernel "$CARGO_TARGET_DIR/aarch64-unknown-none-softfloat/release/tirol-codesign-guest"
  }
  echo "qemu: $(qemu-system-aarch64 --version | head -1)"
  pack "$real/guest.bin" $(for f in $files; do echo "$real/$f"; done)
  guest "$real/guest.bin" | tee "$real/guest.txt"
  # Each guest cdhash must equal the independent Python reading.
  python3 -I -c '
import json, sys
idx = {j["file"]: j["cdhash"] for j in map(json.loads, open(sys.argv[1]))}
got = {l.split()[2]: l.split()[3][7:] for l in open(sys.argv[2]) if "cdhash=" in l}
assert got == idx, (got, idx)
print("guest cdhash == independent.py for", len(got), "binaries")' "$real/independent.jsonl" "$real/guest.txt"
  # Harness negative control: an already-tampered binary must fail the guest run.
  cp "$real/lld" "$real/tampered"
  python3 -I -c 'import sys; p = sys.argv[1]; d = bytearray(open(p, "rb").read()); d[0x4000 - 7] ^= 1; open(p, "wb").write(d)' "$real/tampered"
  pack "$real/bad.bin" "$real/tampered"
  if guest "$real/bad.bin" > "$real/bad.txt"; then echo "guest negative control: FAIL (tampered binary passed)"; exit 1; fi
  grep -q "K08 guest: FAIL" "$real/bad.txt" && grep -q "tampered" "$real/bad.txt"
  echo "guest negative control: tampered binary refused:"
  sed -n '/K08 guest: FAIL/,/right/p' "$real/bad.txt"
else
  echo "K08 check: QEMU guest NOT RUN (no real binaries or no qemu-system-aarch64)"
fi
# C05 wiring: exec/on_map/csops around runtime/start's launch, then the launched program at EL0.
(cd c05 && cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings)
if [ -d ../../runtime/start ] && command -v qemu-system-aarch64 >/dev/null && [ -n "${K08_REAL_DIR:-}" ]; then
  set +e; (cd c05 && python3 -I tools/qemu.py "$real/c05"); rc=$?; set -e
  case $rc in
    0) echo "K08 check: C05 guest load pass" ;;
    2) echo "K08 check: C05 guest load BLOCKED (loader refuses LC_CODE_SIGNATURE; see README Stubs)" ;;
    *) echo "K08 check: C05 guest load FAIL"; exit 1 ;;
  esac
else
  echo "K08 check: C05 guest load NOT RUN (no runtime/start, qemu or llvm tools)"
fi
if [ -n "${MUTATE:-}" ]; then python3 -I mutants.py; fi
echo "K08 check: pass"
