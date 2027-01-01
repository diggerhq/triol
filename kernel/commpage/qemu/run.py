#!/usr/bin/env python3
"""Boot the K10 probe kernel under QEMU TCG and save its transcript.

Usage: run.py ELF --log FILE [--cpu CPU] [--smp N] [--timeout S]
Keeps `K10Q` and `T0` lines. Exit 0 when `K10Q END` arrived; grading is probe.py's job.
"""
import argparse, os, selectors, subprocess, sys, time

p = argparse.ArgumentParser()
p.add_argument("elf")
p.add_argument("--log", required=True)
p.add_argument("--cpu", default="max")
p.add_argument("--smp", default="1")
p.add_argument("--timeout", type=float, default=300.0)
a = p.parse_args()

qemu = os.environ.get("QEMU", "qemu-system-aarch64")
machine = os.environ.get("TIROL_MACHINE", "virt-8.2,gic-version=3,virtualization=off,secure=off")
cmd = [qemu, "-machine", machine, "-accel", "tcg", "-cpu", a.cpu, "-smp", a.smp, "-m", "512M",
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
        if line.startswith(("K10Q", "T0 ")):
            lines.append(line)
        if line == "K10Q END":
            done = True
proc.kill()
_, err = proc.communicate()
ver = subprocess.run([qemu, "--version"], capture_output=True, text=True).stdout.splitlines()[0]
os.makedirs(os.path.dirname(a.log) or ".", exist_ok=True)
with open(a.log, "w") as f:
    f.write("# " + ver + "\n# " + " ".join(cmd) + "\n" + "\n".join(lines) + "\n")
    if not done:
        f.write("# TIMEOUT\n")
if err.strip():
    sys.stderr.write(err.decode(errors="replace"))
if not done:
    print("RESULT fail: timeout or no K10Q END", file=sys.stderr)
    sys.exit(2)
