#!/usr/bin/env python3
"""B06 diag check: independent evidence behind the T0 records.

Runs a `diag` build of the B06 kernel under the same QEMU profile as the T0 runner
(qa/runner/t0.py qemu_command), with a fresh challenge, and checks the TIROL DIAG
lines against the T0 records it also prints. The T0 runner itself must reject these
builds (untyped output after BOOT); check.sh asserts that separately.

Usage: diag.py g1|probes <elf> --log <path>
"""
import argparse
import json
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


def diag(lines, kind):
    out = []
    for line in lines:
        if line.startswith(f"TIROL DIAG {kind} "):
            out.append(dict(KV.findall(line)))
    return out


def ends(lines):
    return {int(e["launch"]): e for e in diag(lines, "END")}


def check_common(lines, challenge, records):
    started = {int(l.split()[2]) for l in lines if l.startswith("T0 START ")}
    for n in sorted(started - set(ends(lines))):
        fail(f"launch {n} never ended (no task exit, descriptors and frames kept)")
    got = [l for l in lines if l.startswith("T0 ")]
    want = [r.replace("CHALLENGE", challenge) for r in records]
    if got != want:
        fail(f"T0 records differ from the expected sequence:\n{got}\n{want}")
    if lines[-1] != "T0 END":
        fail(f"last line {lines[-1]!r}, want T0 END then power-off")
    base = diag(lines, "BASELINE")
    if base != [{"frames": "0", "tables": "0"}]:
        fail(f"baseline {base}")
    for n, e in ends(lines).items():
        if e["left"] != "0" or e["closed"] != "3":
            fail(f"launch {n}: descriptors closed={e['closed']} left={e['left']}")
    last = diag(lines, "END")[-1]
    if (last["frames"], last["tables"]) != ("0", "0"):
        fail(f"frames not returned after the last task: {last}")
    for s in diag(lines, "SVC"):
        if s["imm"] != "0x80":
            fail(f"SVC immediate {s['imm']}, want 0x80")


def check_g1(lines, challenge):
    check_common(lines, challenge, G1)
    launches = diag(lines, "LAUNCH")
    if [(l["pid"], l["asid"]) for l in launches] != [("1", "1"), ("2", "2"), ("3", "3")]:
        fail(f"pid/asid per launch {launches}")
    for l in launches:
        if int(l["frames"]) != int(l["pages"]):
            fail(f"launch {l['pid']}: {l['frames']} user frames for {l['pages']} pages")
    e = ends(lines)
    for n in (1, 2, 3):
        if e[n]["released"] != launches[n - 1]["pages"]:
            fail(f"launch {n}: released {e[n]['released']} of {launches[n - 1]['pages']}")
        if (e[n]["frames"], e[n]["tables"]) != ("0", "0"):
            fail(f"launch {n}: frames live after exit {e[n]}")
    faults = diag(lines, "FAULT")
    if len(faults) != 1 or faults[0]["launch"] != "2":
        fail(f"faults {faults}")
    f = faults[0]
    esr, far, sp = int(f["esr"], 16), int(f["far"], 16), int(f["sp_el0"], 16)
    if esr >> 26 != 0x24 or not 4 <= esr & 0x3F <= 7:
        fail(f"ESR {esr:#x}: want a lower-EL data abort, translation fault")
    page = 1 << 14
    guard = (sp + page - 1) // page * page - 0x8000
    if not guard <= far < guard + page or f["name"] != "GUARD":
        fail(f"FAR {far:#x} outside the guard page {guard:#x} (sp {sp:#x})")
    if e[2]["svcs"] != "0":
        fail("the fault task made calls before faulting")
    calls = [s for s in diag(lines, "SVC") if s["launch"] in ("1", "3")]
    pids = {(s["launch"], s["x0"]) for s in calls if s["x16"] == "20"}
    if pids != {("1", "0x1"), ("3", "0x3")}:
        fail(f"getpid results {pids}")


def check_probes(lines, challenge):
    check_common(lines, challenge, PROBES)
    launches = diag(lines, "LAUNCH")
    first_start = lines.index("T0 START 1")
    if [lines.index(l) < first_start for l in lines if l.startswith("TIROL DIAG LAUNCH")][:2] != [True, True]:
        fail("tasks 1 and 2 were not both live before task 1 ran")
    a, b = launches[0], launches[1]
    if a["pid"] == b["pid"] or a["asid"] == b["asid"]:
        fail(f"live tasks share a pid or asid: {a} {b}")
    if int(b["frames"]) != 2 * int(a["frames"]) or int(b["tables"]) != 2 * int(a["tables"]):
        fail(f"frame counts do not show two live spaces: {a} {b}")
    for n in ("1", "2"):
        calls = [s for s in diag(lines, "SVC") if s["launch"] == n]
        writes = [(s["x0"], s["c"]) for s in calls if s["x16"] == "4"]
        # pid bytes, NULL-ish 0x10, guard, partial tail, zero length
        if writes != [("0x4", "0"), ("0xe", "1"), ("0xe", "1"), ("0xe", "1"), ("0x0", "0")]:
            fail(f"launch {n}: write results {writes}")
        if ("0x4e", "1") not in [(s["x0"], s["c"]) for s in calls if s["x16"] == "999"]:
            fail(f"launch {n}: unknown call 999 did not return ENOSYS with carry")
        if [s["x0"] for s in calls if s["x16"] == "20"] != [f"0x{n}", f"0x{n}"]:
            fail(f"launch {n}: getpid results")


G1 = ["T0 BOOT 14", "T0 START 1", "T0 DATA 1 1 CHALLENGE", "T0 EXIT 1 37", "T0 START 2",
      "T0 FAULT 2 GUARD", "T0 START 3", "T0 DATA 3 1 CHALLENGE", "T0 EXIT 3 37",
      "T0 CLEAN 0 0", "T0 END"]
PROBES = json.loads((Path(__file__).resolve().parents[1] / "expect/probes.json").read_text())


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("scenario", choices=["g1", "probes"])
    ap.add_argument("elf")
    ap.add_argument("--log", required=True)
    args = ap.parse_args()
    challenge, lines = run(args.elf, args.log)
    (check_g1 if args.scenario == "g1" else check_probes)(lines, challenge)
    print(f"diag {args.scenario}: trap, pid/asid and frame evidence consistent")


if __name__ == "__main__":
    main()
