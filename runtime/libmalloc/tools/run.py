#!/usr/bin/env python3
"""Boot the L07 guest kernel under QEMU TCG and grade its T0 transcript.

Usage: run.py KERNEL [--expect FILE] [--log FILE] [--decoded FILE] [--timeout S]
Exit 0 only when the run reached `T0 END` and every T0 line equals FILE exactly.
--decoded writes a readable view (DATA payloads decoded, joined per launch and fd).
"""
import argparse, difflib, os, re, selectors, subprocess, sys, time

p = argparse.ArgumentParser()
p.add_argument("kernel")
p.add_argument("--expect")
p.add_argument("--log")
p.add_argument("--decoded")
p.add_argument("--timeout", type=float, default=120.0)
a = p.parse_args()

qemu = os.environ.get("QEMU", "qemu-system-aarch64")
machine = os.environ.get("TIROL_MACHINE", "virt-8.2,gic-version=3,virtualization=off,secure=off")
cmd = [qemu, "-machine", machine, "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", "512M",
       "-display", "none", "-monitor", "none", "-serial", "stdio", "-nic", "none", "-no-reboot",
       "-kernel", a.kernel]
proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
sel = selectors.DefaultSelector()
sel.register(proc.stdout, selectors.EVENT_READ)
buf, lines, done, deadline = b"", [], False, time.monotonic() + a.timeout
while not done and time.monotonic() < deadline and len(lines) < 20000:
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
        if line.startswith("T0 "):
            lines.append(line)
        if line == "T0 END":
            done = True
proc.kill()
_, err = proc.communicate()
ver = subprocess.run([qemu, "--version"], capture_output=True, text=True).stdout.splitlines()[0]


def decode(lines):
    """Join DATA payloads per (launch, fd) between other records; decode as text."""
    out, cur, data = [], None, b""
    def flush():
        nonlocal cur, data
        if cur:
            for t in data.decode("utf-8", "replace").splitlines():
                out.append(f"[{cur[0]}:{cur[1]}] {t}")
        cur, data = None, b""
    for l in lines:
        m = re.fullmatch(r"T0 DATA (\d+) (\d+) ([0-9a-f]*)", l)
        if m:
            key = (m.group(1), m.group(2))
            if key != cur:
                flush()
                cur = key
            data += bytes.fromhex(m.group(3))
        else:
            flush()
            out.append(l)
    flush()
    return out


if a.log:
    os.makedirs(os.path.dirname(a.log) or ".", exist_ok=True)
    with open(a.log, "w") as f:
        f.write("# " + ver + "\n# " + " ".join(cmd) + "\n" + "\n".join(lines) + "\n")
        if not done:
            f.write("# TIMEOUT\n")
if a.decoded:
    with open(a.decoded, "w") as f:
        f.write("\n".join(decode(lines)) + "\n")
sys.stdout.write("\n".join(decode(lines)) + "\n")
if err.strip():
    sys.stderr.write(err.decode(errors="replace"))
if not done:
    print("RESULT fail: timeout or no T0 END", file=sys.stderr)
    sys.exit(2)
if any(l.startswith("T0 PANIC") for l in lines):
    print("RESULT fail: T0 PANIC", file=sys.stderr)
    sys.exit(1)
if a.expect:
    want = [l for l in open(a.expect).read().splitlines() if l and not l.startswith("#")]
    if want != lines:
        diff = difflib.unified_diff(decode(want), decode(lines), "expected", "observed", lineterm="", n=1)
        sys.stderr.write("\n".join(list(diff)[:60]) + "\n")
        print("RESULT fail: transcript differs from " + a.expect, file=sys.stderr)
        sys.exit(1)
    print("RESULT pass", file=sys.stderr)
