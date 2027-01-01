#!/usr/bin/env bash
# Link-only experiment. The I07 interface contains no libc implementation.
set -euo pipefail
cd "$(dirname "$0")/.."
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
pin=984a54c5730aa93e41f066d8cce9a0db35c070ab
git show "$pin:research/libsystem-gaps/data/libsystem_c.tbd" > "$out/libsystem_c.tbd"
echo "4ab539f3b6911914f786a10d6c0f206bc11d789247dd096ba42bb6fbb4e1d5d8  $out/libsystem_c.tbd" | sha256sum -c -
cargo build --manifest-path ../plan/Cargo.toml --target-dir "$out/target" --bin tplan --locked --offline
sh build-protected.sh "$out"
# Keep the same provider build and change only the final link in scratch.
ld=$(command -v ld64.lld)
cat > "$out/ld64.lld" <<'SH'
#!/bin/sh
exec "$REAL_LD" "$@" -reexport_library "$TBD"
SH
chmod +x "$out/ld64.lld"
PATH="$out:$PATH" REAL_LD="$ld" TBD="$out/libsystem_c.tbd" sh build-protected.sh "$out/umbrella"
cd "$out"
clang --target=arm64-apple-macos14 -ffreestanding -fno-stack-protector -x c -c -o caller.o - <<'C'
extern unsigned char _DefaultRuneLocale[];
int main(void) { return _DefaultRuneLocale[0]; }
C
link() {
    ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_fixup_chains \
        -no_adhoc_codesign -no_function_starts -no_data_in_code_info -no_uuid \
        -pagezero_size 0x4000 -syslibroot "$PWD" -L. -o caller caller.o "$1"
}
if link libSystem.B.dylib 2>error; then
    echo "Direct export now available. Recheck the route." >&2
    exit 1
fi
grep -F 'undefined symbol: __DefaultRuneLocale' error
link umbrella/libSystem.B.dylib
llvm-objdump --macho --bind caller | grep -E 'libSystem +__DefaultRuneLocale$'
python3 -I - <<'PY'
import json
import subprocess

provider = "/usr/lib/libSystem.B.dylib"
for path, code, reason, image, detail in [
    ("libSystem.B.dylib", 1, "unresolved_symbol", "/bin/caller", "__DefaultRuneLocale in " + provider),
    ("umbrella/libSystem.B.dylib", 2, "reexport_dylib", provider, ""),
]:
    p = subprocess.run([
        "target/debug/tplan", "--main", "/bin/caller", "--image", "/bin/caller=caller",
        "--image", provider + "=" + path, "--slide", "/bin/caller=0x100000000",
        "--slide", provider + "=0x200000000",
    ], stdout=subprocess.PIPE)
    expected = dict(v=0, status="fail" if code == 1 else "unsupported",
                    reason=reason, image=image, detail=detail)
    if p.returncode != code or json.loads(p.stdout) != expected:
        raise SystemExit(f"Unexpected result for {path}: {p.returncode} {p.stdout!r}")
    print(path, reason)
PY
