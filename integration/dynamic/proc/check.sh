#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."
p=integration/dynamic/proc
out=$(mktemp -d)
echo "C06-2 artifacts $out"
pin() {
    git cat-file -e "$1^{commit}" 2>/dev/null || git fetch --no-tags origin "$1"
    git archive "$1" "$2" | tar -x -C "$out/pin"
}
mkdir "$out/pin"
pin be27ce09e8ce8ffd712ef4a7ed5cfb44de232450 kernel/signals
pin eea716ee93153a793f771791ff013f95d085fcac integration/spawn-guest
pin aa10a7d7faae0c324b05a26aaa58f579f5687dbe integration/jobctl
if [[ ${C06_THREADS:-0} == 1 ]]; then
    pin af14247fbd2d46cb5a607e5e82373aa1f842da45 integration/dynamic/kernel
fi
python3 "$p/stage.py" "$out"
export TIROL_C06_FIXTURES="$out/images"
f=$TIROL_C06_FIXTURES
sh integration/dynamic/fixtures/build.sh "$f" >"$out/images.log" 2>&1
kernel=$out/integration/dynamic/kernel
target=aarch64-unknown-none-softfloat
compile() {
    clang --target=arm64-apple-macos14 -O2 -ffreestanding -fno-builtin -fno-stack-protector "$@" -c -o "$out/main.o"
    ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign \
        -no_function_starts -no_data_in_code_info -no_fixup_chains -pagezero_size 0x4000 \
        -o "$f/c06prog" "$out/main.o" "$f/libSystem.B.dylib" "$f/libc06.dylib"
    python3 -I runtime/start/tools/round_linkedit.py "$f/c06prog"
    sha256sum "$f/c06prog"
}
run() {
    local name=$1 expect=$2
    shift 2
    cargo build --offline --release --manifest-path "$kernel/Cargo.toml" --target "$target" "$@" || return 1
    python3 -m qa.runner.t0 qemu "$kernel/target/$target/release/tirol-dynamic" \
        --input-addr 0x41000000 --expect-file "$expect" --out "$out/$name.json"
}
expect=integration/dynamic/expect/dynamic.json
compile "$p/probe.c"
run routes "$expect"
reject() {
    local name=$1 record=$2
    shift 2
    if run "$name" "$expect" "$@"; then exit 1; fi
    python3 "$p/reject.py" "$out/$name.json" "$record"
}
reject wait4 "T0 EXIT 1 41" --features wrong-wait
compile -DUNKNOWN "$p/probe.c"
reject unknown "T0 UNSUPPORTED 1 bsd_999"
compile -DADESC "$p/probe.c"
reject adesc "T0 UNSUPPORTED 1 bsd_244"
spawn=$out/pin/integration/spawn-guest
compile "$spawn/probe.S"
run spawn "$spawn/probe.json"
for key in {a..w} Z B P; do
    compile -I"$out/pin/integration/jobctl" "-DKEY='$key'" "$p/job.c"
    case "$key" in
        [g-l]) nr=37 ;;
        [m-p]) nr=7 ;;
        q) nr=111 ;;
        v|Z|B|P) nr=2 ;;
        *) run "job-$key" "$spawn/probe.json"; continue ;;
    esac
    reject "job-$key" "T0 UNSUPPORTED 1 bsd_$nr"
done
clang --target=arm64-apple-macos14 -O2 -ffreestanding -fno-builtin -fno-stack-protector \
    -c "$spawn/spawn.c" -o "$out/full.o"
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign \
    -no_function_starts -no_data_in_code_info -no_fixup_chains -pagezero_size 0x4000 \
    -o "$f/c06prog" "$out/full.o" "$spawn/libSystem.tbd"
python3 -I runtime/start/tools/round_linkedit.py "$f/c06prog"
python3 -I integration/signatures/fixtures.py "$f"
cp "$f/c06prog.signed" "$f/c06prog"
expect=$spawn/guest.json
reject full "T0 FAULT 1 UNRESOLVED_SYMBOL"
echo "C06-2 route checks complete (known gaps reproduced)"
