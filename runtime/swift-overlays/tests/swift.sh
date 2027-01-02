#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
ulimit -c 0
resource=$(swiftc -print-target-info | python3 -c 'import json,sys; print(json.load(sys.stdin)["paths"]["runtimeResourcePath"])')
clang -O2 -fvisibility=hidden -I"$resource" -c executor.c -o "$out/executor.o"
clang -O2 -c tests/hooks.c -o "$out/hooks.o"
swiftc -parse-as-library -D L16_HOST tests/Probe.swift "$out"/*.o -ldispatch -o "$out/probe"
SWIFT_BACKTRACE=disable python3 - "$out/probe" <<'PY'
import signal, subprocess, sys
def run(*args):
    return subprocess.run([sys.argv[1], *args], capture_output=True, timeout=10)
p = run()
if (p.returncode, p.stdout, p.stderr) != (0, b"sum=204\n", b""):
    sys.exit(str(p))
print("Swift host global hook, sum=204")
p = run("--double")
if p.returncode != -signal.SIGILL or b"tried to resume its continuation more than once" not in p.stderr:
    sys.exit(str(p))
print("Swift host checked continuation double resume: SIGILL")
PY
