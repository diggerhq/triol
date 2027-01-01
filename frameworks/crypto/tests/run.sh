#!/usr/bin/env bash
set -euo pipefail
w=$1
inc=(-Itests -I"$w/api" -I"$w/third_party/boringssl/include" -I.)
cc=(gcc -std=c11 -Wall -Werror -O2 "${inc[@]}")
libs=("$w/build/libcrypto.a" -lstdc++ -pthread)
"${cc[@]}" -c digest.c -o "$w/digest.o"
"${cc[@]}" -c unsupported.c -o "$w/unsupported.o"
"${cc[@]}" -c cryptor.c -o "$w/cryptor.o"
ar rcs "$w/libCommonCrypto.a" "$w"/{digest,unsupported,cryptor}.o
for t in check probe; do
    "${cc[@]}" "tests/$t.c" "$w/libCommonCrypto.a" "${libs[@]}" -o "$w/$t"
done
sed 's/? kCCModeECB : kCCModeCBC;/? kCCModeECB : kCCModeECB;/' cryptor.c >"$w/wrong.c"
"${cc[@]}" tests/probe.c "$w/wrong.c" "$w/libCommonCrypto.a" "${libs[@]}" -o "$w/wrong"
python3 -I tests/grade.py "$w"
cross=(clang --target=arm64-apple-macos14 -ffreestanding -nostdinc -isystem
       "$(clang -print-resource-dir)/include" -Itests/libc "${inc[@]}")
for src in digest.c cryptor.c unsupported.c tests/probe.c; do
    "${cross[@]}" -c "$src" -o "$w/$(basename "$src" .c).arm.o"
done
"${cross[@]}" -S unsupported.c -o "$w/traps.s"
grep -Eq 'svc[[:space:]]+#(0x1051|4177)' "$w/traps.s"
echo 'PASS Darwin arm64 objects and unsupported SVC instruction (no guest execution)'
