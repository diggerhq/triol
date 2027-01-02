"""Require an exact T0 transcript, including the missing-provider launch."""
import json
from pathlib import Path
import subprocess
import sys

work, elf, mode = sys.argv[1:]
spec = json.loads(Path(__file__).parents[1].joinpath("expected.json").read_text())
out = spec["stdout" if mode == "normal" else "latin1_stdout"].encode()
assert spec["stdout"] != spec["latin1_stdout"]
lines = ["T0 BOOT 14"]
for n in range(1, 5):
    lines.append(f"T0 START {n}")
    if n == 3:
        lines.append("T0 FAULT 3 MISSING_DYLIB")
        continue
    lines.append(f"T0 DATA {n} 1 {out.hex()}")
    err = spec["stderr"].encode()
    for part in (err[:-1], err[-1:]):
        lines.append(f"T0 DATA {n} 2 {part.hex()}")
    lines.append(f"T0 EXIT {n} {spec['status']}")
lines.extend(["T0 CLEAN 0 0", "T0 END"])
expected = Path(work, mode + ".json")
expected.write_text(json.dumps(lines))
for i in range(3 if mode == "normal" else 1):
    log = Path(work, f"{mode}-{i}.json")
    cmd = [sys.executable, "-m", "qa.runner.t0", "qemu", elf,
           "--input-addr", "0x41000000", "--expect-file", expected, "--out", log]
    subprocess.run(cmd, check=True)
    print(mode, i, json.loads(log.read_text())["serial_sha256"])

if mode == "latin1":
    # Require the positive oracle itself to reject the changed executable.
    rejected = Path(work, "rejected.json")
    cmd[cmd.index("--expect-file") + 1] = Path(work, "normal.json")
    cmd[-1] = rejected
    result = subprocess.run(cmd)
    verdict = json.loads(rejected.read_text())["verdict"]
    if result.returncode == 0 or verdict["reason"] != "wrong_challenge":
        sys.exit(f"expected stdout mismatch, got {verdict}")
    print("Latin-1 stdout rejected as required")
