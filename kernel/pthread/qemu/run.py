#!/usr/bin/env python3
"""Boot the K01 QEMU guest and check every seed's transcript.

Usage: run.py ELF --expect FILE [--seeds N] [--log FILE] [--timeout S]

The guest runs the EL0 program once per seed and prints `PTHQ s=<n> <line>`
for each line it writes, `PTHQ STAT s=<n> ...` when a seed ends and
`PTHQ END pass=<n>` at the end. Each seed's lines must equal FILE exactly.

Exit 0 and `RESULT pass` only when all N seeds match and end cleanly;
1 and `RESULT fail` on any difference; 2 and `RESULT timeout` when no
`PTHQ END` arrives in time (a hung guest never passes).
"""
import argparse, os, re, selectors, subprocess, sys, time

p = argparse.ArgumentParser()
p.add_argument("elf")
p.add_argument("--expect", required=True)
p.add_argument("--seeds", type=int, default=100)
p.add_argument("--log")
p.add_argument("--timeout", type=float, default=60.0)
a = p.parse_args()

qemu = os.environ.get("QEMU", "qemu-system-aarch64")
machine = os.environ.get("TIROL_MACHINE", "virt-8.2,gic-version=3,virtualization=off,secure=off")
cmd = [qemu, "-machine", machine, "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", "512M",
       "-display", "none", "-monitor", "none", "-serial", "stdio", "-nic", "none", "-no-reboot",
       "-kernel", a.elf]
start = time.monotonic()
proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
sel = selectors.DefaultSelector()
sel.register(proc.stdout, selectors.EVENT_READ)
buf, lines, done, deadline = b"", [], False, start + a.timeout
while not done and time.monotonic() < deadline and len(buf) < 1 << 16:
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
        if line.startswith("PTHQ"):
            lines.append(line)
        if line.startswith("PTHQ END") or line.startswith("PTHQ KPANIC") or line.startswith("PTHQ RUST_PANIC"):
            done = True
elapsed = time.monotonic() - start
proc.kill()
_, err = proc.communicate()
if a.log:
    with open(a.log, "w") as f:
        f.write("# " + " ".join(cmd) + "\n" + "\n".join(lines) + "\n")
        if not done:
            f.write("# TIMEOUT\n")

want = open(a.expect).read().splitlines()
seeds, stats, other = {}, {}, []
for l in lines:
    m = re.match(r"PTHQ STAT s=(\d+) (.*)", l)
    if m:
        stats[int(m[1])] = m[2]
        continue
    m = re.match(r"PTHQ s=(\d+) (.*)", l)
    if m:
        seeds.setdefault(int(m[1]), []).append(m[2])
        continue
    other.append(l)

def blocks(s):
    m = re.search(r"blocks=(\d+)", stats.get(s, ""))
    return int(m[1]) if m else 0

ran = sorted(stats)
print(f"qemu guest: {len(ran)} seeds ended, {sum(blocks(s) for s in ran)} ulock blocks, "
      f"{elapsed:.1f}s")
if not done:
    last = max(seeds, default=None)
    print(f"timeout after {a.timeout:.0f}s; last seed with output: {last}; "
          f"seeds finished: {len(ran)}")
    print("RESULT timeout")
    sys.exit(2)
bad = []
for s in range(a.seeds):
    if s not in stats:
        bad.append(f"seed {s}: did not finish")
    elif "result=Ok(Exit(0))" not in stats[s]:
        bad.append(f"seed {s}: {stats[s]}")
    elif seeds.get(s, []) != want:
        bad.append(f"seed {s}: transcript differs: {seeds.get(s, [])}")
if other != [f"PTHQ BEGIN seeds={a.seeds}", f"PTHQ END pass={a.seeds}"]:
    bad.append(f"framing: {other}")
if bad:
    print("\n".join(bad[:10]))
    if err.strip():
        sys.stderr.write(err.decode(errors="replace"))
    print("RESULT fail")
    sys.exit(1)
print(f"all {a.seeds} seeds match {a.expect}")
print("RESULT pass")
