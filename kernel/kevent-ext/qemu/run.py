#!/usr/bin/env python3
"""Boot the K04 guest harness under QEMU and compare its K04Q transcript.

Adapted from kernel/events/qemu/run.py (F07).

Usage: run.py ELF [--expect FILE] [--log FILE] [--timeout S] [--icount]

Runs qemu-system-aarch64 -M virt,gic-version=3 -cpu cortex-a72 -nographic
-nic none -kernel ELF (stdlib only; run with python3 -I; no NIC, so no
network option ROM is needed). Keeps `K04Q` lines and the kernel's
`T0 UNSUPPORTED <case> <what>` lines; `K04Q STAT` lines (timing-dependent)
are written to stderr and the log but not compared. Stops at the overall `K04Q PASS` / `K04Q FAIL` or at `K04Q PANIC`,
or at the wall-clock timeout. Exit 0 only when the compared lines equal FILE
exactly and the run ended with `K04Q PASS`; 1 on a mismatch or FAIL; 2 on a
timeout or missing terminal line.
"""
import argparse
import difflib
import os
import selectors
import subprocess
import sys
import time

p = argparse.ArgumentParser()
p.add_argument("elf")
p.add_argument("--expect")
p.add_argument("--log")
p.add_argument("--timeout", type=float, default=60.0)
p.add_argument("--icount", action="store_true",
               help="deterministic instruction counting (-icount shift=4)")
a = p.parse_args()

qemu = os.environ.get("QEMU", "qemu-system-aarch64")
cmd = [qemu, "-M", "virt,gic-version=3", "-cpu", "cortex-a72", "-m", "128M",
       "-nographic", "-no-reboot", "-nic", "none", "-kernel", a.elf]
if a.icount:
    cmd += ["-icount", "shift=4,align=off,sleep=off"]

proc = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                        stderr=subprocess.PIPE)
sel = selectors.DefaultSelector()
sel.register(proc.stdout, selectors.EVENT_READ)
buf, lines, stats, final = b"", [], [], None
deadline = time.monotonic() + a.timeout
while final is None and time.monotonic() < deadline and len(buf) < 1 << 20:
    if not sel.select(timeout=0.2):
        if proc.poll() is not None:
            break
        continue
    chunk = os.read(proc.stdout.fileno(), 4096)
    if not chunk:
        break
    buf += chunk
    while b"\n" in buf and final is None:
        raw, buf = buf.split(b"\n", 1)
        line = raw.decode("ascii", "replace").rstrip("\r")
        if line.startswith("K04Q STAT"):
            stats.append(line)
        elif line.startswith("K04Q") or line.startswith("T0 "):
            lines.append(line)
            if line in ("K04Q PASS", "K04Q FAIL") or line.startswith("K04Q PANIC"):
                final = line
elapsed = a.timeout - (deadline - time.monotonic())
proc.kill()
_, err = proc.communicate()
text = "".join(s + "\n" for s in lines)
if a.log:
    with open(a.log, "w") as f:
        f.write("# " + " ".join(cmd) + "\n" + text + "".join(s + "\n" for s in stats))
        f.write("# wall %.1fs%s\n" % (elapsed, "" if final else " TIMEOUT"))
sys.stdout.write(text)
for s in stats:
    print(s, file=sys.stderr)
if err.strip():
    sys.stderr.write(err.decode(errors="replace").rstrip("\n") + "\n")
if final is None:
    print("RESULT fail: timeout or no terminal record", file=sys.stderr)
    sys.exit(2)
if a.expect:
    with open(a.expect) as f:
        want = f.read()
    if text != want:
        sys.stderr.writelines(difflib.unified_diff(
            want.splitlines(True), text.splitlines(True), "expected", "observed"))
        print("RESULT fail: transcript differs", file=sys.stderr)
        sys.exit(1)
if final != "K04Q PASS":
    print("RESULT fail: " + final, file=sys.stderr)
    sys.exit(1)
print("RESULT pass (%.1fs)" % elapsed, file=sys.stderr)
