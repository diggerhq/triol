# SPDX-License-Identifier: Apache-2.0
import json
import signal
import subprocess
import sys
from pathlib import Path

out = Path(sys.argv[1])
vectors = json.loads(Path("tests/vectors.json").read_text())
for expected, status in [("ok", 0), ("SIGILL", -signal.SIGILL)]:
    for case in vectors[expected]:
        run = subprocess.run([out / "test", case], capture_output=True, timeout=15)
        if (run.returncode, run.stdout, run.stderr) != (status, b"ok\n" if not status else b"", b""):
            sys.exit(f"{case}: expected {expected}, got {run}")
        print(case, expected)

obj = out / "executor.o"
for key, option in [("imports", "-u"), ("exports", "-U")]:
    symbols = subprocess.check_output(["llvm-nm", "-gj", option, obj], text=True).split()
    swift = [s for s in symbols if s.startswith("_swift_")]
    if sorted(symbols if key == "imports" else swift) != sorted(vectors[key]):
        sys.exit(f"unexpected {key}: {symbols}")
asm = subprocess.check_output(["llvm-objdump", "-d", obj], text=True)
for entry in ("Delay", "Deadline"):
    body = asm.split(f"<_swift_task_enqueueGlobalWith{entry}>:")[1].split("\n\n")[0]
    if "d40982c1" not in body or "brk" not in body:
        sys.exit(f"missing unsupported trap in {entry}")
print("arm64 Mach-O imports, exports and unsupported instructions ok")
