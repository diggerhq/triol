#!/usr/bin/env python3
"""Boot the A07 probe kernel under QEMU TCG and compare its TRAPQ transcript.

Usage: run.py ELF [--expect FILE] [--log FILE] [--timeout S]
Stops QEMU after the KPANIC line (the deliberate EL1 exception) or at timeout.
Exit 0 only when the transcript equals FILE exactly.
"""
import argparse, os, selectors, subprocess, sys, time

p = argparse.ArgumentParser()
p.add_argument("elf")
p.add_argument("--expect")
p.add_argument("--log")
p.add_argument("--timeout", type=float, default=10.0)
a = p.parse_args()

qemu = os.environ.get("QEMU", "qemu-system-aarch64")
machine = os.environ.get("TIROL_MACHINE", "virt-8.2,gic-version=3,virtualization=off,secure=off")
cmd = [qemu, "-machine", machine, "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", "512M",
       "-display", "none", "-monitor", "none", "-serial", "stdio", "-nic", "none", "-no-reboot",
       "-kernel", a.elf]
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
    while b"\n" in buf:
        raw, buf = buf.split(b"\n", 1)
        line = raw.decode("ascii", "replace").rstrip("\r")
        if line.startswith("TRAPQ"):
            lines.append(line)
        if line.startswith("TRAPQ KPANIC") or line.startswith("TRAPQ RETURNED"):
            done = True
timed_out = not done
proc.kill()
_, err = proc.communicate()
text = "\n".join(lines) + "\n"
if a.log:
    with open(a.log, "w") as f:
        f.write("# " + " ".join(cmd) + "\n" + text)
        if timed_out:
            f.write("# TIMEOUT\n")
sys.stdout.write(text)
if err.strip():
    sys.stderr.write(err.decode(errors="replace"))
if timed_out:
    print("RESULT fail: timeout or no terminal record", file=sys.stderr)
    sys.exit(2)
if a.expect:
    want = open(a.expect).read()
    if text != want:
        import difflib
        sys.stderr.writelines(difflib.unified_diff(want.splitlines(True), text.splitlines(True), "expected", "observed"))
        print("RESULT fail: transcript differs", file=sys.stderr)
        sys.exit(1)
    print("RESULT pass", file=sys.stderr)
