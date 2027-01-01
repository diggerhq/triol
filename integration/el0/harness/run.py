#!/usr/bin/env python3
"""Boot the B03 harness under QEMU TCG and check its EL0Q transcript.

Usage: run.py ELF --expect FILE [--log FILE] [--cpu CPU] [--timeout S]

Stops QEMU at the first terminal record (KPANIC, FAIL, RUST_PANIC,
RETURNED_FROM_KERNEL_ABORT) or at the timeout. Fails (exit 1) on:
  - a KPANIC not immediately preceded by KERNEL_ABORT_NEXT (unplanned panic),
  - RUST_PANIC or RETURNED_FROM_KERNEL_ABORT,
  - a transcript different from --expect.
Exit 2 on timeout / no terminal record. Exit 0 only on an exact match.
"""
import argparse, difflib, os, selectors, subprocess, sys, time

p = argparse.ArgumentParser()
p.add_argument("elf")
p.add_argument("--expect", required=True)
p.add_argument("--log")
p.add_argument("--cpu", default="max")
p.add_argument("--timeout", type=float, default=20.0)
a = p.parse_args()

qemu = os.environ.get("QEMU", "qemu-system-aarch64")
machine = os.environ.get("TIROL_MACHINE", "virt-8.2,gic-version=3,virtualization=off,secure=off")
cmd = [qemu, "-machine", machine, "-accel", "tcg", "-cpu", a.cpu, "-smp", "1", "-m", "512M",
       "-display", "none", "-monitor", "none", "-serial", "stdio", "-nic", "none", "-no-reboot",
       "-kernel", a.elf]
TERMINAL = ("EL0Q KPANIC", "EL0Q FAIL", "EL0Q RUST_PANIC", "EL0Q RETURNED_FROM_KERNEL_ABORT")

proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
sel = selectors.DefaultSelector()
sel.register(proc.stdout, selectors.EVENT_READ)
buf, lines, done, deadline = b"", [], False, time.monotonic() + a.timeout
while not done and time.monotonic() < deadline and len(buf) < 65536:
    if not sel.select(timeout=0.2):
        if proc.poll() is not None:
            break
        continue
    chunk = os.read(proc.stdout.fileno(), 4096)
    if not chunk:
        break
    buf += chunk
    while b"\n" in buf and not done:
        raw, buf = buf.split(b"\n", 1)
        line = raw.decode("ascii", "replace").rstrip("\r")
        if line.startswith("EL0Q"):
            lines.append(line)
        if line.startswith(TERMINAL):
            done = True
proc.kill()
_, err = proc.communicate()
text = "\n".join(lines) + "\n"
verdict, code = "pass", 0
for i, line in enumerate(lines):
    if line.startswith("EL0Q KPANIC") and (i == 0 or lines[i - 1] != "EL0Q KERNEL_ABORT_NEXT"):
        verdict, code = "fail: unplanned kernel panic", 1
    if line.startswith(("EL0Q RUST_PANIC", "EL0Q RETURNED_FROM_KERNEL_ABORT")):
        verdict, code = "fail: " + line[5:], 1
if not done:
    verdict, code = "fail: timeout or no terminal record", 2
elif code == 0:
    want = open(a.expect).read()
    if text != want:
        sys.stderr.writelines(difflib.unified_diff(
            want.splitlines(True), text.splitlines(True), "expected", "observed"))
        verdict, code = "fail: transcript differs", 1
if a.log:
    with open(a.log, "w") as f:
        f.write("# " + " ".join(cmd) + "\n" + text + f"# RESULT {verdict}\n")
sys.stdout.write(text)
if err.strip():
    sys.stderr.write(err.decode(errors="replace"))
print("RESULT " + verdict, file=sys.stderr)
sys.exit(code)
