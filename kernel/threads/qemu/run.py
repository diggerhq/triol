#!/usr/bin/env python3
"""Boot the F03 harness kernel under QEMU TCG and compare its F03Q transcript.

Usage: run.py ELF [--expect FILE] [--log FILE] [--timeout S] [--icount]
Keeps F03Q lines, drops `F03Q STAT` (timing-dependent counts) from the
comparison but writes them to the log. Stops at `F03Q END` or `F03Q PANIC`.
Exit 0 only when the transcript equals FILE exactly.
"""
import argparse, os, selectors, subprocess, sys, time

p = argparse.ArgumentParser()
p.add_argument("elf")
p.add_argument("--expect")
p.add_argument("--log")
p.add_argument("--timeout", type=float, default=60.0)
p.add_argument("--icount", action="store_true", help="deterministic instruction counting")
a = p.parse_args()

qemu = os.environ.get("QEMU", "qemu-system-aarch64")
machine = os.environ.get("TIROL_MACHINE", "virt-8.2,gic-version=3,virtualization=off,secure=off")
cmd = [qemu, "-machine", machine, "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", "512M",
       "-display", "none", "-monitor", "none", "-serial", "stdio", "-nic", "none", "-no-reboot",
       "-kernel", a.elf]
if a.icount:
    cmd += ["-icount", "shift=0,align=off,sleep=off"]
proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
sel = selectors.DefaultSelector()
sel.register(proc.stdout, selectors.EVENT_READ)
buf, lines, stats, done = b"", [], [], False
deadline = time.monotonic() + a.timeout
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
        if line.startswith("F03Q STAT"):
            stats.append(line)
        elif line.startswith("F03Q"):
            lines.append(line)
        if line.startswith("F03Q END") or line.startswith("F03Q PANIC"):
            done = True
timed_out = not done
proc.kill()
_, err = proc.communicate()
text = "\n".join(lines) + "\n"
if a.log:
    with open(a.log, "w") as f:
        f.write("# " + " ".join(cmd) + "\n" + text + "".join(s + "\n" for s in stats))
        if timed_out:
            f.write("# TIMEOUT\n")
sys.stdout.write(text)
for s in stats:
    print(s, file=sys.stderr)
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
