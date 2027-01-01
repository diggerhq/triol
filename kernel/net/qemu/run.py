#!/usr/bin/env python3
"""Boot the K06 guest harness under QEMU and grade its transcript.

Usage: run.py ELF [--log FILE] [--timeout S] [--expect-fail CASE,...]

Two virtio-net devices on `-netdev hubport,hubid=0` with no host backend (the
argv is refused if any host-facing network option appears), as F10's harness.
Keeps `K06Q`, `K06U` and `T0` lines. Exit 0 when every case passes (or, with
--expect-fail, when exactly the named cases fail and the rest pass); 1 on a
mismatch; 2 on a timeout, a panic or no terminal record. Stdlib only; run
with python3 -I.
"""
import argparse
import os
import re
import selectors
import subprocess
import sys
import time

BACKENDS = re.compile(r"\b(user|tap|socket|stream|dgram|vde|bridge|l2tpv3|vhost-user|vhost-vdpa|netmap|af-xdp|passt)\b|hostfwd|guestfwd|smb=|tftp=|(^|\s)-(nic|net|virtfs|fsdev|chardev)(\s|$)|virtiofs|9p")

p = argparse.ArgumentParser()
p.add_argument("elf")
p.add_argument("--log")
p.add_argument("--timeout", type=float, default=120.0)
p.add_argument("--expect-fail", default="")
a = p.parse_args()

qemu = os.environ.get("QEMU", "qemu-system-aarch64")
machine = os.environ.get("TIROL_MACHINE", "virt-8.2")
cmd = [qemu, "-machine", f"{machine},gic-version=3,virtualization=off,secure=off",
       "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", "256M", "-display", "none",
       "-nodefaults", "-no-reboot", "-serial", "stdio", "-monitor", "none",
       "-global", "virtio-mmio.force-legacy=false",
       "-netdev", "hubport,id=client,hubid=0",
       "-device", "virtio-net-device,netdev=client,mac=52:54:00:88:00:02",
       "-netdev", "hubport,id=fixture,hubid=0",
       "-device", "virtio-net-device,netdev=fixture,mac=52:54:00:88:00:01",
       "-kernel", a.elf]
for i, x in enumerate(cmd):
    if x == "-netdev" and cmd[i + 1].split(",")[0] != "hubport":
        sys.exit("refused: netdev backend is not isolated")
if BACKENDS.search(" ".join(cmd[:-1])):
    sys.exit("refused: host-facing option in argv")

proc = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                        stderr=subprocess.PIPE)
sel = selectors.DefaultSelector()
sel.register(proc.stdout, selectors.EVENT_READ)
buf, lines, final = b"", [], None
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
        if line.startswith(("K06Q", "K06U", "T0 ")):
            lines.append(line)
            if line in ("K06Q PASS", "K06Q FAIL") or line.startswith("K06Q PANIC"):
                final = line
elapsed = a.timeout - (deadline - time.monotonic())
proc.kill()
_, err = proc.communicate()
text = "".join(s + "\n" for s in lines)
if a.log:
    with open(a.log, "w") as f:
        f.write("# " + " ".join(cmd) + "\n" + text)
        f.write("# wall %.1fs%s\n" % (elapsed, "" if final else " TIMEOUT"))
sys.stdout.write(text)
if err.strip():
    sys.stderr.write(err.decode(errors="replace").rstrip("\n") + "\n")
if final is None or final.startswith("K06Q PANIC"):
    print("RESULT fail: " + (final or "timeout or no terminal record"), file=sys.stderr)
    sys.exit(2)
# Every T0 record must match the A08 runner's grammar (qa/runner/t0.py).
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../../qa/runner"))
import t0  # noqa: E402
for l in lines:
    f = l.split(" ")
    if f[0] == "T0":
        g = t0.GRAMMAR.get(f[1])
        if g is None or len(f) - 2 != len(g) or not all(
                re.fullmatch(p, x) for p, x in zip(g, f[2:])):
            print("RESULT fail: malformed T0 record: " + l, file=sys.stderr)
            sys.exit(1)
cases = {}
for l in lines:
    m = re.match(r"K06Q CASE (\S+) (PASS|FAIL)", l)
    if m:
        cases[m.group(1)] = m.group(2)
want_fail = {c for c in a.expect_fail.split(",") if c}
failed = {c for c, r in cases.items() if r == "FAIL"}
if not cases or failed != want_fail or (final == "K06Q PASS") != (not want_fail):
    print(f"RESULT fail: failed={sorted(failed)} expected={sorted(want_fail)}", file=sys.stderr)
    sys.exit(1)
print("RESULT pass: %d cases, failed as expected: %s (%.1fs)"
      % (len(cases), sorted(failed) or "none", elapsed), file=sys.stderr)
