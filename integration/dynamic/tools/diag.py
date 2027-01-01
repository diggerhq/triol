#!/usr/bin/env python3
"""C06 diag check: independent evidence behind the T0 records.

Runs a `diag` build of the C06 kernel under the same QEMU profile as the T0 runner
(qa/runner/t0.py qemu_command), with a fresh challenge, and checks the TIROL DIAG
lines against the T0 records it also prints:

- launches 1 and 2 place every image (main, libSystem, libc06, dyld) at a different
  address, and every bound pointer value differs between them;
- the two stream pointers rebase to their own data objects, all other fixups target code,
  and main has a bind into libc06's text (the imported function);
- every system call comes from libSystem's text of the same launch (real C04 code
  at its slid address), the first getpid precedes the write (libc06's initializer
  calls it through its own bound pointer), and the write carries the challenge;
- launches 3 and 4 are refused before START, with nothing left mapped;
- each task ends with all frames and tables returned.

The T0 runner itself must reject these builds (untyped output after BOOT); check.sh
asserts that separately.

Usage: diag.py dynamic <elf> --log <path>
"""
import argparse
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT))
from qa.runner.t0 import PLACEHOLDER, qemu_command  # noqa: E402

INPUT_ADDR = 0x41000000
KV = re.compile(r"(\w+)=(\S+)")
MAIN = "/bin/c06prog"
LIBSYSTEM = "/usr/lib/libSystem.B.dylib"
LIBC06 = "/usr/lib/libc06.dylib"
DYLD = "/usr/lib/dyld"
SYS_EXIT, SYS_WRITE, SYS_GETPID = 1, 4, 20


def fail(msg):
    sys.exit(f"diag: {msg}")


def run(elf, log):
    challenge = os.urandom(16)
    command, _ = qemu_command(elf, INPUT_ADDR)
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "challenge.bin"
        path.write_bytes(challenge)
        command = [a.replace(PLACEHOLDER, str(path)) for a in command]
        try:
            p = subprocess.run(command, capture_output=True, timeout=60, stdin=subprocess.DEVNULL)
        except subprocess.TimeoutExpired:
            fail("QEMU did not power off within 60 s (PSCI SYSTEM_OFF expected)")
    text = p.stdout.decode("ascii", "replace")
    Path(log).write_text(f"# challenge {challenge.hex()}\n# qemu rc {p.returncode}\n" + text)
    if p.returncode != 0:
        fail(f"QEMU exited {p.returncode}")
    return challenge.hex(), text.splitlines()


def diag(lines, kind, launch=None):
    out = []
    for line in lines:
        if line.startswith(f"TIROL DIAG {kind} "):
            d = dict(KV.findall(line))
            if launch is None or d.get("launch") == str(launch):
                out.append(d)
    return out


def h(x):
    return int(x, 16)


def images(lines, n):
    base = {i["path"]: h(i["base"]) for i in diag(lines, "IMAGE", n)}
    segs = [(s["path"], h(s["va"]), h(s["va"]) + h(s["len"]), int(s["perm"]))
            for s in diag(lines, "SEG", n)]
    return base, segs


def text_of(segs, path):
    return [(lo, hi) for p, lo, hi, perm in segs if p == path and perm & 4]


def inside(x, spans):
    return any(lo <= x < hi for lo, hi in spans)


def check_launch(lines, n, challenge):
    base, segs = images(lines, n)
    for p in (MAIN, LIBSYSTEM, LIBC06, DYLD):
        if p not in base:
            fail(f"launch {n}: no image {p}")
    exec_spans = [(lo, hi) for _, lo, hi, perm in segs if perm & 4]
    fixups = diag(lines, "FIXUP", n)
    if not fixups:
        fail(f"launch {n}: no fixups")
    # Only the two known stream rebases may point outside executable text.
    lib = Path(os.environ.get("TIROL_C06_FIXTURES", Path(__file__).resolve().parents[1] / "build/fixtures")) / "libSystem.B.dylib"
    nm = subprocess.check_output(["llvm-nm", "-an", lib], text=True)
    data = {name: base[LIBSYSTEM] + int(off, 16)
            for off, name in re.findall(r"^([0-9a-fA-F]+) [Dd] (\S+)$", nm, re.M)}
    streams = {data["___stdoutp"]: data["_out"], data["___stderrp"]: data["_err"]}
    writable = [(lo, hi) for p, lo, hi, perm in segs if p == LIBSYSTEM and perm == 3]
    for f in fixups:
        slot, value = h(f["at"]), h(f["value"])
        if slot in streams:
            if (value != streams.pop(slot) or not inside(slot, writable)
                    or not inside(value, writable)):
                fail(f"launch {n}: wrong stream rebase at {slot:#x}")
            continue
        if not inside(h(f["value"]), exec_spans):
            fail(f"launch {n}: fixup at {f['at']} = {f['value']} is outside every image's text")
    if streams:
        fail(f"launch {n}: missing stream rebases")
    main_text, c06_text = text_of(segs, MAIN), text_of(segs, LIBC06)
    main_data = [(lo, hi) for p, lo, hi, perm in segs if p == MAIN and not perm & 4]
    imported = [f for f in fixups if inside(h(f["at"]), main_data) and inside(h(f["value"]), c06_text)]
    if not imported:
        fail(f"launch {n}: main has no bound pointer into libc06's text")
    sys_text = text_of(segs, LIBSYSTEM)
    svcs = diag(lines, "SVC", n)
    for s in svcs:
        if not inside(h(s["site"]), sys_text):
            fail(f"launch {n}: system call from {s['site']}, outside libSystem's text {sys_text}")
    calls = [int(s["x16"]) for s in svcs]
    if SYS_WRITE not in calls or calls[-1] != SYS_EXIT:
        fail(f"launch {n}: calls {calls} lack write or do not end in exit")
    if SYS_GETPID not in calls[: calls.index(SYS_WRITE)]:
        fail(f"launch {n}: no getpid before the write (initializer did not run)")
    if f"T0 DATA {n} 1 {challenge}" not in lines:
        fail(f"launch {n}: the write did not carry the challenge")
    if f"T0 EXIT {n} 37" not in lines:
        fail(f"launch {n}: no EXIT 37")
    end = diag(lines, "END", n)
    if len(end) != 1:
        fail(f"launch {n} never ended")
    e = end[0]
    if e["left"] != "0" or e["frames"] != "0" or e["tables"] != "0":
        fail(f"launch {n} left state behind: {e}")
    if int(e["released"]) == 0:
        fail(f"launch {n} released no frames")
    return base, {h(f["at"]) - base[MAIN]: h(f["value"]) for f in fixups if inside(h(f["at"]), main_data)}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("scenario", choices=["dynamic"])
    ap.add_argument("elf")
    ap.add_argument("--log", required=True)
    a = ap.parse_args()
    challenge, lines = run(a.elf, a.log)
    if "T0 END" not in lines:
        fail("no T0 END")
    (b1, f1), (b2, f2) = (check_launch(lines, n, challenge) for n in (1, 2))
    for p in (MAIN, LIBSYSTEM, LIBC06, DYLD):
        if b1[p] == b2[p]:
            fail(f"launches 1 and 2 share the {p} address {b1[p]:#x}")
    if f1.keys() != f2.keys():
        fail("launches 1 and 2 bound different slots")
    same = [k for k in f1 if f1[k] == f2[k]]
    if same:
        fail(f"launches 1 and 2 bound equal values at main offsets {[hex(k) for k in same]}")
    for n, what in ((3, "MissingDylib"), (4, "FixupBounds")):
        r = diag(lines, "REFUSED", n)
        if len(r) != 1 or not any(what in l for l in lines if l.startswith(f"TIROL DIAG REFUSED launch={n} ")):
            fail(f"launch {n} was not refused as {what}")
        if diag(lines, "LAUNCH") and any(d["pid"] == str(n) for d in diag(lines, "LAUNCH")):
            fail(f"launch {n} became a task")
        if any(l.startswith(f"TIROL DIAG SVC launch={n} ") for l in lines):
            fail(f"launch {n} ran")
    if "T0 CLEAN 0 0" not in lines:
        fail("not clean")
    print(f"diag dynamic: ok (challenge {challenge}, main at {b1[MAIN]:#x} and {b2[MAIN]:#x}, "
          f"libc06 at {b1[LIBC06]:#x} and {b2[LIBC06]:#x})")


if __name__ == "__main__":
    main()
