#!/usr/bin/env python3
"""Boot the K07 probe kernel under QEMU TCG and compare its K07Q and T0 transcript.

Usage: run.py ELF [--expect FILE] [--log FILE] [--cpu CPU] [--smp N] [--timeout S]
`K07Q MEASURED` lines vary by host and run: they are logged, not compared.
Exit 0 only when every other K07Q and T0 line equals FILE exactly.
"""
import argparse, difflib, os, selectors, subprocess, sys, time

p = argparse.ArgumentParser()
p.add_argument("elf")
p.add_argument("--expect")
p.add_argument("--log")
p.add_argument("--cpu", default="max")
p.add_argument("--smp", default="1")
p.add_argument("--timeout", type=float, default=60.0)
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
        if line.startswith("K07Q") or line.startswith("T0 "):
            lines.append(line)
        if line == "K07Q END":
            done = True
proc.kill()
_, err = proc.communicate()
ver = subprocess.run([qemu, "--version"], capture_output=True, text=True).stdout.splitlines()[0]
compared = [l for l in lines if not l.startswith("K07Q MEASURED")]
text = "\n".join(compared) + "\n"
if a.log:
    os.makedirs(os.path.dirname(a.log) or ".", exist_ok=True)
    with open(a.log, "w") as f:
        f.write("# " + ver + "\n# " + " ".join(cmd) + "\n" + "\n".join(lines) + "\n")
        if not done:
            f.write("# TIMEOUT\n")
sys.stdout.write("\n".join(lines) + "\n")
if err.strip():
    sys.stderr.write(err.decode(errors="replace"))
if not done:
    print("RESULT fail: timeout or no K07Q END", file=sys.stderr)
    sys.exit(2)
if a.expect:
    want = open(a.expect).read()
    if text != want:
        sys.stderr.writelines(difflib.unified_diff(want.splitlines(True), text.splitlines(True), "expected", "observed"))
        print("RESULT fail: transcript differs", file=sys.stderr)
        sys.exit(1)
    print("RESULT pass", file=sys.stderr)
