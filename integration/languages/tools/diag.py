#!/usr/bin/env python3
"""F08-5 diag evidence: run the `diag` kernel build under QEMU (same command line as the
T0 runner, qa/runner/t0.py qemu_command) and check each launch's refusal independently
of the T0 reason name. The T0 runner rejects this build (untyped TIROL DIAG lines).

Usage: tools/diag.py ELF --log LOG [--expect-file F]
The expected refusals are in vectors/f08-5-v0.json ("diag"). Exit 0 only if every
launch has exactly one TIROL DIAG REFUSED line whose text contains its expected detail,
and the run ends with T0 CLEAN 0 0 and T0 END.
"""
import argparse
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT))
from qa.runner.t0 import PLACEHOLDER, qemu_command  # noqa: E402

INPUT_ADDR = 0x41000000


def fail(msg):
    sys.exit(f"diag: {msg}")


def run(elf, log, timeout):
    command, _ = qemu_command(elf, INPUT_ADDR)
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "input.bin"
        path.write_bytes(os.urandom(16))
        command = [a.replace(PLACEHOLDER, str(path)) for a in command]
        try:
            p = subprocess.run(command, capture_output=True, timeout=timeout,
                               stdin=subprocess.DEVNULL)
        except subprocess.TimeoutExpired:
            fail(f"QEMU did not power off within {timeout} s")
    text = p.stdout.decode("ascii", "replace")
    Path(log).write_text(f"# qemu rc {p.returncode}\n" + text)
    if p.returncode != 0:
        fail(f"QEMU exited {p.returncode}")
    return text.splitlines()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("elf")
    ap.add_argument("--log", required=True)
    ap.add_argument("--vectors", default=str(Path(__file__).resolve().parents[1] / "vectors/f08-5-v0.json"))
    ap.add_argument("--timeout", type=int, default=240)
    a = ap.parse_args()
    want = json.loads(Path(a.vectors).read_text())["diag"]
    lines = run(a.elf, a.log, a.timeout)
    if any(l.startswith("T0 PANIC") for l in lines):
        fail("panic: " + next(l for l in lines if l.startswith("T0 PANIC")))
    for w in want:
        n = w["launch"]
        got = [l for l in lines if l.startswith(f"TIROL DIAG REFUSED launch={n} ")]
        if len(got) != 1:
            fail(f"launch {n}: {len(got)} REFUSED lines, want 1")
        if w["detail"] not in got[0]:
            fail(f"launch {n}: refusal {got[0]!r} lacks {w['detail']!r}")
        print(f"launch {n} ({w['case']}): {got[0][len('TIROL DIAG '):]}")
    tail = [l for l in lines if l.startswith("T0 ")][-2:]
    if tail != ["T0 CLEAN 0 0", "T0 END"]:
        fail(f"run ended {tail}")
    print("diag: PASS")


if __name__ == "__main__":
    main()
