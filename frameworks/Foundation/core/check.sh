#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
set -- Strings.m Collections.m Values.m
for src in "$@" Darwin.m tests/probe.m; do
    clang -target arm64-apple-macos13 -ffreestanding -Wall -Werror \
        -Wno-unused-command-line-argument -c "$src" -o "$out/${src##*/}.o"
done
echo "Darwin arm64 objects compiled"
if [ "${SANITIZE:-0}" = 1 ]; then
    set -- "$@" -fsanitize=address,undefined -fno-sanitize-recover=all
    # GNU runtime retains class metadata globally. Host.m checks live instances.
    export ASAN_OPTIONS=detect_leaks=0
fi
clang -Wall -Werror -O1 "$@" tests/*.m -l:libobjc.so.4 -o "$out/probe"
python3 - "$out/probe" <<'PY'
import json, subprocess, sys
with open("tests/cases.json") as f:
    cases = json.load(f)["cases"]
for arg, status, message in cases:
    result = subprocess.run([sys.argv[1]] + ([arg] if arg else []),
                            capture_output=True, timeout=5)
    if (result.returncode, result.stdout, result.stderr) != (status, (message+"\n").encode(), b""):
        raise SystemExit(f"unexpected {result!r}")
    print(f"{arg or 'probe'}: {status} {message}")
PY
