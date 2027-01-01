#!/usr/bin/env python3
"""AZ04 QEMU cases: the console is found through SPCR alone, and every bad
table ends in one named TIROL FAIL line on the early console, never silence.

Stdlib only. Usage: check.py <probe-elf> [--out DIR]
Each case boots the probe with two PL011s wired to separate files and waits
for a terminal line (READY, FAIL, PANIC) or a timeout.
"""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

QEMU = os.environ.get("QEMU", "qemu-system-aarch64")
TIMEOUT = float(os.environ.get("SPCR_TIMEOUT", "30"))
SPCR_RE = re.compile(
    r"TIROL SPCR v=0 rev=([0-9]+) type=0x([0-9a-f]{2}) iface=(pl011|sbsa32|sbsa) "
    r"base=0x([0-9a-f]{16}) width=(8|32) access=([0-9]) baud=([0-9]+) gsiv=([0-9]+) table=0x([0-9a-f]+)")
TERMINAL = re.compile(r"^TIROL (READY|FAIL .*|PANIC)$", re.M)


class CheckError(Exception):
    pass


def lines(text):
    out = text.split("\n")
    if out and out[-1] == "":
        out.pop()
    return [line.removesuffix("\r") for line in out]


def grade_ok(text, base):
    """A positive transcript: exactly four lines, SPCR-derived base as given."""
    got = lines(text)
    if len(got) != 4 or got[0] != "TIROL BOOT" or got[2:] != ["TIROL CONSOLE SPCR", "TIROL READY"]:
        raise CheckError(f"positive transcript differs: {got}")
    m = SPCR_RE.fullmatch(got[1])
    if not m:
        raise CheckError(f"bad SPCR record {got[1]!r}")
    if int(m[4], 16) != base or m[2] != "03" or m[3] != "pl011":
        raise CheckError(f"SPCR record names base 0x{int(m[4], 16):x} type {m[2]}, expected PL011 at 0x{base:x}")
    table = int(m[9], 16)
    if not 0x4000_0000 <= table < 0x6000_0000:
        raise CheckError(f"SPCR table address 0x{table:x} is not in guest RAM")
    return {"rev": int(m[1]), "type": m[2], "iface": m[3], "base": hex(base), "baud": int(m[7]),
            "gsiv": int(m[8]), "table": hex(table)}


def grade_fail(text, expected):
    """A negative transcript: one named failure line and nothing else."""
    got = lines(text)
    if got != [expected]:
        raise CheckError(f"expected only {expected!r}, got {got}")
    return {"line": expected}


CASES = [
    # name, machine, mutation, grader on (serial0, serial1)
    ("spcr-virt-8.2", "virt-8.2", None, lambda s0, s1: grade_ok(s0, 0x0900_0000) | empty(s1)),
    ("spcr-virt", "virt", None, lambda s0, s1: grade_ok(s0, 0x0900_0000) | empty(s1)),
    ("spcr-moved-to-uart1", "virt", "uart1", lambda s0, s1: empty(s0) | grade_ok(s1, 0x0904_0000)),
    ("neg-wrong-interface", "virt", "type", lambda s0, s1: grade_fail(s0, "TIROL FAIL SPCR_INTERFACE 0x0") | empty(s1)),
    ("neg-checksum", "virt", "checksum", lambda s0, s1: grade_fail(s0, "TIROL FAIL SPCR_CHECKSUM") | empty(s1)),
    ("neg-base-in-ram", "virt", "ram", lambda s0, s1: grade_fail(s0, "TIROL FAIL SPCR_IN_RAM 0x40000000") | empty(s1)),
    ("neg-base-not-uart", "virt", "rtc", lambda s0, s1: grade_fail(s0, "TIROL FAIL SPCR_NOT_PL011 0x9010000") | empty(s1)),
    ("neg-no-acpi", "virt,acpi=off", None, lambda s0, s1: grade_fail(s0, "TIROL FAIL ACPI_FW_CFG") | empty(s1)),
]


def empty(text):
    if text:
        raise CheckError(f"expected no output on this port, got {lines(text)}")
    return {}


def boot(elf, machine, mutation, tmp):
    s0, s1 = Path(tmp, "serial0.txt"), Path(tmp, "serial1.txt")
    for p in (s0, s1):
        p.write_bytes(b"")
    name, _, extra = machine.partition(",")
    cmd = [QEMU, "-machine", f"{name},gic-version=3,virtualization=off,secure=off" + (f",{extra}" if extra else ""),
           "-cpu", "max", "-accel", "tcg", "-m", "512M", "-smp", "1", "-display", "none", "-monitor", "none",
           "-serial", f"file:{s0}", "-serial", f"file:{s1}", "-nic", "none", "-no-reboot", "-kernel", str(elf)]
    if mutation:
        cmd += ["-fw_cfg", f"name=opt/tirol/spcr-mutation,string={mutation}"]
    proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    start = time.monotonic()
    try:
        while time.monotonic() - start < TIMEOUT:
            if proc.poll() is not None:
                raise CheckError(f"QEMU exited {proc.returncode}: {proc.stderr.read().decode(errors='replace')}")
            both = s0.read_text(errors="replace") + s1.read_text(errors="replace")
            if TERMINAL.search(both):
                time.sleep(0.3)  # let any stray bytes after the terminal line land
                break
            time.sleep(0.1)
        else:
            raise CheckError(f"no terminal line within {TIMEOUT}s")
    finally:
        proc.kill()
        proc.wait()
    return s0.read_text(errors="replace"), s1.read_text(errors="replace"), cmd, time.monotonic() - start


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("elf")
    ap.add_argument("--out", default="build/az04-evidence")
    args = ap.parse_args()
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    results, failed = [], 0
    for name, machine, mutation, grade in CASES:
        with tempfile.TemporaryDirectory() as tmp:
            try:
                s0, s1, cmd, secs = boot(args.elf, machine, mutation, tmp)
                (out / f"{name}.serial0.txt").write_text(s0)
                (out / f"{name}.serial1.txt").write_text(s1)
                facts = grade(s0, s1)
                status = "pass"
            except CheckError as e:
                facts, status, secs, cmd = {"error": str(e)}, "fail", 0.0, []
                failed += 1
        print(f"{status.upper():4} {name} {json.dumps(facts)}")
        results.append({"case": name, "machine": machine, "mutation": mutation, "status": status,
                        "seconds": round(secs, 2), "facts": facts, "argv": cmd[1:]})
    qemu_version = subprocess.run([QEMU, "--version"], capture_output=True, text=True).stdout.splitlines()[0]
    (out / "results.json").write_text(json.dumps({"v": 0, "ticket": "AZ04", "qemu": qemu_version,
                                                  "cases": results}, indent=1) + "\n")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
