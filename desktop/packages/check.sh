#!/usr/bin/env bash
# H03 check: application bundles and disk images. Builds the fixtures (original Hello.app in
# a universal file, HFSX/H+ volumes in UDIF images, 56 image cases), checks the reader on
# the host against vectors/h03-v0.json, 7-Zip and llvm-lipo, then launches the app from the
# image in the QEMU guest through the T0 runner and requires every negative control to be
# rejected for its own reason.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, python3, clang, ld64.lld and
# llvm-lipo (LLVM 19 or later), 7z (Debian 7zip), qemu-system-aarch64. Logs: build/logs/.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cd "$here"
T=aarch64-unknown-none-softfloat
V=vectors/h03-v0.json
B=build
LOGS=$B/logs
EXPECT=desktop/packages/expect/h03.json
fail() { echo "CHECK FAIL: $*" >&2; exit 1; }
rm -rf "$B"; mkdir -p "$LOGS"
export TIROL_H03_FIXTURES="$here/$B/fixtures"

echo "== fmt, clippy, unit tests, no_std build"
cargo fmt -- --check
cargo fmt --manifest-path guest/Cargo.toml -- --check
cargo clippy --offline --locked --all-targets -- -D warnings
cargo test --offline --locked -q
cargo build --offline --locked -q --lib --target $T
python3 -m py_compile tools/h03img.py tools/fixtures.py

echo "== fixtures (rebuilt from source every run)"
sh fixtures/build.sh "$TIROL_H03_FIXTURES" > "$LOGS/fixtures.txt" 2>&1 \
    || { cat "$LOGS/fixtures.txt" >&2; fail "fixtures"; }
tail -1 "$LOGS/fixtures.txt"
(cd "$TIROL_H03_FIXTURES" && sha256sum Hello Hello.dmg HelloHPlus.dmg hello.arm64 libSystem.B.dylib dyld) \
    | tee "$LOGS/fixtures.sha256"
F=$TIROL_H03_FIXTURES

echo "== host: every image case against $V"
cargo build --offline --locked -q --example h03inspect
./target/debug/examples/h03inspect "$F"/cases/*.dmg > "$LOGS/cases.txt"
python3 - "$V" "$LOGS/cases.txt" <<'PY'
import json, os, sys
v = json.load(open(sys.argv[1]))
got = {}
for line in open(sys.argv[2]):
    path, status, rest = line.rstrip("\n").split(" ", 2)
    got[os.path.basename(path)[:-4]] = (status, rest)
bad = []
for c in v["cases"]:
    status, rest = got.pop(c["name"])
    if c["expect"] == "ok":
        ok = status == "OK" and rest.split()[1] == c["slice"]
    else:
        ok = status == "ERR" and rest == c["expect"] + " " + c["detail"]
    if not ok:
        bad.append(f'{c["name"]}: want {c["expect"]} {c.get("detail", c.get("slice"))}, got {status} {rest}')
bad += [f"{n}: no vector" for n in got]
if bad:
    sys.exit("\n".join(bad))
n = sum(c["expect"] != "ok" for c in v["cases"])
print(f"cases: {len(v['cases'])} ({len(v['cases']) - n} accepted, {n} refused, each with its expected check)")
PY

echo "== host: selected slice = llvm-lipo -thin arm64 = the linked program"
./target/debug/examples/h03inspect --extract "$B/ours.arm64" "$F/Hello.dmg" | grep -q " OK " || fail "Hello.dmg"
llvm-lipo "$F/Hello" -thin arm64 -output "$B/lipo.arm64"
cmp "$B/ours.arm64" "$B/lipo.arm64" && cmp "$B/ours.arm64" "$F/hello.arm64" || fail "slice differs"
llvm-lipo -info "$F/Hello"
echo "slice: identical to llvm-lipo and to the linked arm64 program"

echo "== host: 7-Zip reads the same files from the images"
for img in Hello.dmg HelloHPlus.dmg cases/hello_multileaf.dmg; do
    x="$B/7z/$(basename "$img" .dmg)"
    mkdir -p "$x"
    7z x -y -o"$x" "$F/$img" > "$LOGS/7z-$(basename "$img").txt" 2>&1 || fail "7z $img"
    for f in Hello.app/Contents/Info.plist Hello.app/Contents/MacOS/Hello Hello.app/Contents/PkgInfo README.txt; do
        cmp "$x/Hello/$f" "$F/app/$f" || fail "7z $img: $f differs"
    done
done
echo "7z: Hello.dmg, HelloHPlus.dmg, hello_multileaf.dmg match the source tree"

build() {  # features or -
    cargo build --offline --locked --manifest-path guest/Cargo.toml --target $T \
        --target-dir "$B/k/$1" $([ "$1" = - ] || echo --features "$1") >/dev/null 2>"$LOGS/build-$1.txt" \
        || { cat "$LOGS/build-$1.txt" >&2; fail "build $1"; }
}
elf() { echo "$B/k/$1/$T/debug/tirol-h03-guest"; }
t0() {  # elf out
    (cd "$root" && python3 -m qa.runner.t0 qemu "desktop/packages/$1" --input-addr 0x41000000 \
        --expect-file "$EXPECT" --out "desktop/packages/$2")
}

echo "== QEMU: the app launched from the image (same ELF, two challenges)"
build -
for i in 1 2; do
    out=$(t0 "$(elf -)" "$LOGS/h03-$i.json") || fail "run $i: $out"
    echo "run $i: $out"
done
python3 - "$LOGS" <<'PY'
import json, sys
a, b = (json.load(open(f"{sys.argv[1]}/h03-{i}.json")) for i in (1, 2))
if a["challenge"] == b["challenge"] or a["profile"]["elf_sha256"] != b["profile"]["elf_sha256"]:
    sys.exit("runs must use one ELF and two different challenges")
print(f"h03: same ELF, challenges {a['challenge']} and {b['challenge']} each came back")
PY

echo "== QEMU: negative controls (each must be rejected, with its own reason)"
python3 - "$V" > "$B/negs.txt" <<'PY'
import json, sys
for r in json.load(open(sys.argv[1]))["guest_negatives"]:
    print(r["name"], r["features"], r["reason"], r["got"])
PY
while read -r name f reason got; do
    build "$f"
    if out=$(t0 "$(elf "$f")" "$LOGS/$name.json"); then fail "$name accepted: $out"; fi
    case "$out" in *" $reason "*"$got"*) ;; *) fail "$name rejected for the wrong reason: $out" ;; esac
    echo "$name rejected: $out"
done < "$B/negs.txt"

echo "CHECK PASS: H03"
