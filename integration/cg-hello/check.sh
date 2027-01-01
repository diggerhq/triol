#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../.."
out=$(mktemp -d)
echo "Artifacts: $out"
pin=ab0e02c8508f76c1426bf21b051b082c0154f9ea
golden=3d3402d4bee19b661f337415da963e09712dfe00
for rev in "$pin" "$golden" defa3a5681277a884f80cd8bb4077e9b2dc8fc54 c199b3ef18ff07789f0c6bcba12c41439729f915; do
    git cat-file -e "$rev^{commit}" 2>/dev/null || git fetch --no-tags --depth=1 origin "$rev"
done
git archive "$golden" qa/hello-tirol-text | tar -xC "$out"
git archive "$pin" desktop/wayland-client | tar -x -C "$out"
x=$out/desktop/wayland-client
export X02_OUT=$out/x02
"$x/tools/build.sh"
git archive defa3a5681277a884f80cd8bb4077e9b2dc8fc54 frameworks/CoreGraphics/2d | tar -xC "$out"
git archive c199b3ef18ff07789f0c6bcba12c41439729f915 frameworks/CoreText | tar -xC "$out"
ct=$out/frameworks/CoreText
g=$X02_OUT/gen
m=$X02_OUT/macho
flags=(-O2 -Wall -Werror -Wno-unused-parameter -I"$g" -I"$x/third_party/wayland/src")
target=(-I"$here/tests" -I"$ct/tests/stubs/cf" -I"$ct/include" -I"$out/frameworks/CoreGraphics/2d/include"
        -target arm64-apple-macos14 -nostdlibinc -isystem "$x/tests/stubs/darwin-sdk/include"
        -fno-stack-protector -fno-builtin -ffreestanding)
if [[ -n ${CLANG_RESOURCE_DIR:-} ]]; then target+=(-resource-dir "$CLANG_RESOURCE_DIR"); fi
"${CLANG:-clang}" "${flags[@]}" "${target[@]}" -c "$here/hello.c" -o "$out/hello.o"
link_client() {
    ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_fixup_chains \
    -no_uuid -no_adhoc_codesign -no_function_starts -no_data_in_code_info \
    -pagezero_size 0x4000 -o "$1" "$out/hello.o" "$m/xdg-shell-protocol.o" \
    "$out"/*.tbd "${@:2}"
    python3 -I runtime/start/tools/round_linkedit.py "$1"
}
export TIROL_C06_FIXTURES=$out/fixtures
sh integration/dynamic/fixtures/build.sh "$TIROL_C06_FIXTURES"
python3 "$here/tests/tbd.py" "$TIROL_C06_FIXTURES/libSystem.B.dylib" \
    "$x/tests/stubs/darwin-sdk/libSystem.symbols" "$out/libSystem.B.tbd"
link_client "$out/hello.macho" -rpath @executable_path "$m/libwayland-client.0.dylib"
llvm-objdump --macho --dylibs-used "$out/hello.macho"
# Reproduce the guest stop without changing C06's store or success criteria.
boot() {
    cargo build --offline --locked --manifest-path integration/dynamic/kernel/Cargo.toml \
        --target aarch64-unknown-none-softfloat --target-dir "$out/kernel"
    local status=0
    python3 -m qa.runner.t0 qemu "$out/kernel/aarch64-unknown-none-softfloat/debug/tirol-dynamic" \
        --input-addr 0x41000000 --expect-file integration/dynamic/expect/dynamic.json \
        --out "$out/$1.json" || status=$?
    python3 - "$out/$1.json" "$status" "$2" <<'PY'
import json, sys
path, status, fault = sys.argv[1:]
record = json.load(open(path))
serial = b"".join(bytes.fromhex(data) for ch, _, data in record["events"] if ch == "serial")
print(serial.decode("ascii"))
if not fault:
    sys.exit(int(status))
lines = serial.decode("ascii").splitlines()
if (status == "0" or record["verdict"]["class"] != "guest_failure" or
        lines[lines.index("T0 BOOT 14"):][:3] != ["T0 BOOT 14", "T0 START 1", "T0 FAULT 1 " + fault]):
    sys.exit("guest divergence changed; inspect transcript")
print("BLOCKED before main:", fault)
PY
}
boot baseline ""
cp "$out/hello.macho" "$TIROL_C06_FIXTURES/c06prog"
boot hello LC_RPATH

# Isolate path resolution from store availability. Relink from the same objects.
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -dylib \
    -install_name /usr/lib/libwayland-client.0.dylib -o "$out/libwayland-client.0.dylib" \
    "$m"/wl-*.o "$m/sdk/libSystem.B.tbd"
link_client "$out/absolute" "$out/libwayland-client.0.dylib"
cp "$out/absolute" "$TIROL_C06_FIXTURES/c06prog"
boot absolute MISSING_DYLIB

# Independent host lane. Same renderer, isolated test-only text state.
cg=$out/frameworks/CoreGraphics/2d
qa=$out/qa/hello-tirol-text
curl -fsSL https://deb.debian.org/debian/pool/main/f/fonts-dejavu/fonts-dejavu-core_2.37-8_all.deb -o "$out/fonts.deb"
(cd "$out" && echo "86635b3d25b3655fc11cb3ecc3af59f0bf19643b02b94f2de48bd10253cdba12  fonts.deb" | sha256sum -c -)
dpkg-deb -x "$out/fonts.deb" "$out/fonts"
fonts=$out/fonts/usr/share/fonts/truetype/dejavu
mkdir "$out/sans"
ln -s "$fonts/DejaVuSans.ttf" "$out/sans/"
echo "57f73e11f51999432bf7ab22ce55b6f945d5eca1bf824404cfa9ec2e3718c84e  $out/sans/DejaVuSans.ttf" | sha256sum -c -
cc -std=c11 -D_GNU_SOURCE -O2 -I"$cg/include" -I"$cg/tests/stubs" \
   -I"$ct/include" -I"$ct/tests/stubs/cf" -include "$qa/tests/getters.h" \
   -I"$g" -I"$x/third_party/wayland/src" "$g/xdg-shell-protocol.c" \
   "$cg"/src/*.c "$ct"/src/*.c "$ct/tests/stubs/cf/cf.c" "$here/hello.c" \
   "$here/tests/position.c" -Wl,--wrap=CGContextSetTextPosition \
   "$X02_OUT/host/libwayland-client-upstream.so" \
   $(pkg-config --cflags --libs harfbuzz freetype2 icu-uc) -lm -o "$out/hello"
cargo build --offline --locked --manifest-path desktop/compositor/Cargo.toml \
    --features host --target-dir "$out/host"
TIROL_CT_FONT_PATH="$out/sans" python3 "$here/tests/readback.py" "$out"
