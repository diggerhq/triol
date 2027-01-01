#!/usr/bin/env python3
"""G1 grader: an independent audit of B06's synthetic execution (integration/raw).

Written by the G1 evaluator, not by B06's author. It never edits integration/raw; it builds
B06 from a clean tree with B06's own check, then grades the real kernel ELF under QEMU:

  1. clean build (B06's check.sh, which also runs B06's own controls) and a second,
     separate build of the G1 ELF to compare;
  2. N consecutive cold boots (one new QEMU process each) through the real T0 runner
     (qa/runner/t0.py), each with a fresh random challenge, each replayed from its record
     and re-judged by this script's own parser;
  3. chosen challenge values through this script's own QEMU driver (not t0.py);
  4. trap evidence from QEMU's own exception log (-d int), cross-checked with the diag build;
  5. kernel.md negatives on the real binary: mutated payload bytes inside the real ELF
     (kernel panic, hang, wrong exit code, privileged page) and mutated serial streams
     from real boots (missing terminal, forged output, unexpected panic, stale replay);
  6. B06's own negative vectors, re-run and checked for their own reason;
  7. corrupted transcripts, which `t0 replay` must reject.

Writes grade.json and, with --artifacts, a serial transcript and an asciinema v2 cast of one
boot. The result is a synthetic execution result only: original payloads in QEMU TCG.
Standard library only. Exit 0 when the verdict is pass, 1 on fail.
"""
import argparse
import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
RAW = ROOT / "integration/raw"
T = "aarch64-unknown-none-softfloat"
INPUT_ADDR = 0x41000000
KERNEL_TEXT = 0xFFFF800040200000  # TTBR1 kernel image (ELF program header VirtAddr)

QEMU = os.environ.get("QEMU", "qemu-system-aarch64")
QEMU_ARGS = ["-machine", "virt-8.2,gic-version=3,virtualization=off,secure=off", "-accel", "tcg",
             "-cpu", "max", "-smp", "1", "-m", "512M", "-display", "none", "-monitor", "none",
             "-serial", "stdio", "-nic", "none", "-no-reboot"]

# AArch64 encodings (checked with llvm-mc -show-encoding), little-endian words.
W = lambda x: x.to_bytes(4, "little")  # noqa: E731
GUARD_SEQ = [W(0x910003E9), W(0xD287FFEB), W(0x8B0B0129), W(0x9272C529), W(0xD1402129),
             W(0xF940012A)]  # mov x9,sp .. sub x9,x9,#0x8000; ldr x10,[x9]
B_SELF = W(0x14000000)                                  # b .
PRIV_SEQ = [W(0xD2FFFFE9), W(0xF2D00009), W(0xF2A80409),  # x9 = 0xffff800040200000
            W(0xD503201F), W(0xD503201F), W(0xF940012A)]  # nop nop; ldr x10,[x9]
MOV_X0_37, MOV_X0_36 = W(0xD28004A0), W(0xD2800480)
MACHO_MAGIC = W(0xFEEDFACF)


def sh(cmd, cwd=ROOT, timeout=900, env=None):
    p = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, timeout=timeout,
                       env=env, stdin=subprocess.DEVNULL)
    return p.returncode, p.stdout, p.stderr


def version(cmd):
    try:
        return sh(cmd, timeout=30)[1].splitlines()[0].strip()
    except Exception as exc:  # noqa: BLE001
        return f"unavailable: {exc}"


# -- this grader's own judge (independent of qa/runner/t0.py) -------------------------------

def expected_g1(ch):
    return ["T0 BOOT 14", "T0 START 1", f"T0 DATA 1 1 {ch}", "T0 EXIT 1 37", "T0 START 2",
            "T0 FAULT 2 GUARD", "T0 START 3", f"T0 DATA 3 1 {ch}", "T0 EXIT 3 37",
            "T0 CLEAN 0 0", "T0 END"]


def own_judge(serial, ch):
    """Problems with a G1 serial transcript, judged from scratch. [] means clean."""
    problems = []
    lines = serial.replace("\r\n", "\n").split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    else:
        problems.append("transcript does not end with a newline")
    if any("panic" in l.lower() for l in lines):
        problems.append("a line mentions panic")
    t0 = [l for l in lines if l.startswith("T0 ")]
    if "T0 BOOT 14" in lines:
        after = lines[lines.index("T0 BOOT 14"):]
        if any(not l.startswith("T0 ") for l in after):
            problems.append("untyped output after BOOT")
    if t0 != expected_g1(ch):
        problems.append(f"records differ from G1: {t0}")
    if sum(1 for l in t0 if re.fullmatch(r"T0 EXIT [13] 37", l)) != 2:
        problems.append("guest exit 37 not seen exactly twice")
    if sum(1 for l in t0 if l.startswith("T0 FAULT")) != 1:
        problems.append("not exactly one fault")
    if "T0 CLEAN 0 0" not in t0:
        problems.append("no full recovery (CLEAN 0 0)")
    return problems


# -- own QEMU driver ---------------------------------------------------------------------------

def qemu_run(elf, challenge, timeout=30, int_log=None):
    """Boot `elf` with `challenge` at the reserved page. Returns (serial, rc, timed_out)."""
    with tempfile.TemporaryDirectory(prefix="g1-") as d:
        cf = Path(d) / "challenge.bin"
        cf.write_bytes(challenge)
        cmd = [QEMU, *QEMU_ARGS, "-kernel", str(elf),
               "-device", f"loader,file={cf},addr={INPUT_ADDR:#x},force-raw=on"]
        if int_log:
            cmd += ["-d", "int", "-D", str(int_log)]
        try:
            p = subprocess.run(cmd, capture_output=True, timeout=timeout, stdin=subprocess.DEVNULL)
            return p.stdout.decode(errors="replace"), p.returncode, False
        except subprocess.TimeoutExpired as exc:
            return (exc.stdout or b"").decode(errors="replace"), None, True


def parse_int_log(text):
    """Exceptions QEMU itself took: [{kind, from, to, esr, far, elr}]."""
    out, cur = [], None
    for line in text.splitlines():
        m = re.match(r"Taking exception \d+ \[(.+?)\]", line)
        if m:
            cur = {"kind": m.group(1)}
            out.append(cur)
            continue
        if cur is None:
            continue
        if m := re.match(r"\.\.\.from EL(\d) to EL(\d)", line):
            cur["from"], cur["to"] = int(m.group(1)), int(m.group(2))
        elif m := re.match(r"\.\.\.with ESR 0x([0-9a-f]+)/0x([0-9a-f]+)", line):
            cur["esr"] = int(m.group(2), 16)
        elif m := re.match(r"\.\.\.with FAR 0x([0-9a-f]+)", line):
            cur["far"] = int(m.group(1), 16)
        elif m := re.match(r"\.\.\.with ELR 0x([0-9a-f]+)", line):
            cur["elr"] = int(m.group(1), 16)
    return out


# -- T0 runner (the real one) -----------------------------------------------------------------

def t0(args, timeout=120):
    rc, out, err = sh([sys.executable, "-m", "qa.runner.t0", *args], timeout=timeout)
    return rc, (out + err).strip()


def t0_qemu(elf, out, *extra):
    return t0(["qemu", str(elf), "--input-addr", hex(INPUT_ADDR), "--out", str(out), *extra])


def t0_cmd(out, command, *extra):
    return t0(["run", "--out", str(out), *extra, "--", *command])


def serial_of(record):
    return b"".join(bytes.fromhex(e[2]) for e in record["events"] if e[0] == "serial").decode(
        errors="replace")


# -- binary mutants (real ELF, payload bytes changed in place) --------------------------------

def mutate(elf, payload, out, edit):
    """Copy `elf` to `out` with the embedded `payload` Mach-O replaced by edit(payload)."""
    data, body = elf.read_bytes(), payload.read_bytes()
    if data.count(body) != 1:
        raise RuntimeError(f"{payload.name} is embedded {data.count(body)} times, want 1")
    new = edit(body)
    assert len(new) == len(body) and new != body
    out.write_bytes(data.replace(body, new))
    return out


def replace_once(body, old, new):
    if body.count(old) != 1:
        raise RuntimeError(f"pattern found {body.count(old)} times, want 1")
    return body.replace(old, new)


FILTER = r"""
import sys
mode, arg = sys.argv[1], sys.argv[2]
out = sys.stdout.buffer
for raw in sys.stdin.buffer:
    line = raw.decode(errors="replace").rstrip("\n")
    if mode == "drop" and line == arg:
        continue
    out.write(raw)
    if mode == "inject_after" and line == arg.split("|")[0]:
        out.write((arg.split("|")[1] + "\n").encode())
    out.flush()
"""


def piped(elf, fdir, mode, arg):
    """A command that boots the real ELF and passes its serial through a line filter."""
    f = fdir / "filter.py"
    f.write_text(FILTER)
    q = " ".join([QEMU, *QEMU_ARGS, "-kernel", str(elf), "-device",
                  f"loader,file={{challenge}},addr={INPUT_ADDR:#x},force-raw=on"])
    return ["sh", "-c", f"{q} | {sys.executable} -I {f} {mode} '{arg}'"]


# -- grading ------------------------------------------------------------------------------------

def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--builder", default="local", help="name of this builder")
    ap.add_argument("--boots", type=int, default=10)
    ap.add_argument("--out", type=Path, default=ROOT / "qa/gates/raw/build/grade.json")
    ap.add_argument("--artifacts", type=Path, help="write g1-serial.txt and g1.cast here")
    ap.add_argument("--skip-build", action="store_true", help="reuse integration/raw/build")
    a = ap.parse_args()

    work = ROOT / "qa/gates/raw/build"
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    checks, fails = {}, []

    def check(name, ok, **detail):
        checks[name] = dict(ok=bool(ok), **detail)
        print(f"{'ok  ' if ok else 'FAIL'} {name}" + (f": {detail}" if not ok else ""), flush=True)
        if not ok:
            fails.append(name)

    rc, head, _ = sh(["git", "rev-parse", "HEAD"])
    dirty = sh(["git", "status", "--porcelain", "--", "integration/raw", "qa/runner"])[1].strip()
    graded = {"repo": "diggerhq/triol", "commit": head.strip(),
              "integration_raw_tree": sh(["git", "rev-parse", "HEAD:integration/raw"])[1].strip(),
              "qa_runner_tree": sh(["git", "rev-parse", "HEAD:qa/runner"])[1].strip(),
              "clean_worktree": dirty == ""}
    env = {"builder": a.builder, "os": platform.platform(), "python": platform.python_version(),
           "qemu": version([QEMU, "--version"]), "rustc": version(["rustc", "--version"]),
           "llvm_mc": version(["llvm-mc", "--version"])}
    check("worktree clean under integration/raw and qa/runner", dirty == "", status=dirty)

    # 1. clean build with B06's own check (which also runs B06's controls)
    elf = RAW / "build/k/-" / T / "debug/tirol-raw"
    if not a.skip_build:
        shutil.rmtree(RAW / "build", ignore_errors=True)
        t = time.monotonic()
        rc, out, err = sh(["integration/raw/check.sh"])
        (work / "b06-check.log").write_text(out + err)
        check("B06 check.sh from a clean tree", rc == 0 and "CHECK PASS: B06" in out,
              seconds=round(time.monotonic() - t, 1), tail=(out + err).strip().splitlines()[-1:])
    check("kernel ELF built", elf.is_file())
    if not elf.is_file():
        return finish(a, graded, env, checks, fails, {})
    elf_sha = hashlib.sha256(elf.read_bytes()).hexdigest()

    # second build in a separate target dir: same inputs must give the same ELF
    rc, _, err = sh(["cargo", "build", "--offline", "--locked", "--manifest-path",
                     "integration/raw/kernel/Cargo.toml", "--target", T, "--target-dir",
                     str(work / "rebuild")],
                    env=dict(os.environ, TIROL_PAYLOADS=str(RAW / "build/payloads")))
    re_elf = work / "rebuild" / T / "debug/tirol-raw"
    re_sha = hashlib.sha256(re_elf.read_bytes()).hexdigest() if re_elf.is_file() else None
    checks["rebuild in a second target dir"] = {"ok": True, "same_elf": re_sha == elf_sha,
                                                "rebuild_sha256": re_sha, "info_only": True}

    # 2. consecutive cold boots through the real T0 runner
    boots = []
    for i in range(1, a.boots + 1):
        rec_path = work / f"boot-{i:02}.json"
        rc, msg = t0_qemu(elf, rec_path)
        rec = json.loads(rec_path.read_text()) if rec_path.is_file() else None
        r = {"boot": i, "runner_rc": rc, "runner": msg}
        if rec:
            ser = serial_of(rec)
            rrc, rmsg = t0(["replay", str(rec_path)])
            r.update(challenge=rec["challenge"], verdict=rec["verdict"], stop=rec["stop"],
                     after_end=rec["after_end"], serial_sha256=rec["serial_sha256"],
                     elapsed_s=rec["elapsed_s"], elf_sha256=rec["profile"].get("elf_sha256"),
                     replay_rc=rrc, own_judge=own_judge(ser, rec["challenge"]))
        r["ok"] = bool(rec) and rc == 0 and r["replay_rc"] == 0 and not r["own_judge"] \
            and r["elf_sha256"] == elf_sha
        boots.append(r)
        print(f"boot {i}: {'clean' if r['ok'] else 'NOT CLEAN'} {r.get('challenge')} {msg}",
              flush=True)
    chs = [b.get("challenge") for b in boots]
    check(f"{a.boots} consecutive clean cold boots", all(b["ok"] for b in boots) and
          len(boots) == a.boots, clean=sum(b["ok"] for b in boots))
    check("every boot had a different challenge", len(set(chs)) == len(chs))

    # 3. chosen challenge values, own driver
    chosen = {"zeros": bytes(16), "ones": b"\xff" * 16, "ascending": bytes(range(16)),
              "newlines": b"\n" * 16, "T0 text": b"T0 END\nT0 PANIC "[:16],
              "random": os.urandom(16)}
    varied = {}
    for name, ch in chosen.items():
        ser, qrc, to = qemu_run(elf, ch)
        p = own_judge(ser, ch.hex())
        varied[name] = {"challenge": ch.hex(), "qemu_rc": qrc, "timed_out": to, "problems": p}
    check("chosen challenge values echoed exactly (own driver)",
          all(not v["problems"] and v["qemu_rc"] == 0 for v in varied.values()), runs=varied)

    # 4. trap evidence from QEMU's own exception log
    log = work / "qemu-int.log"
    ch = os.urandom(16)
    ser, qrc, _ = qemu_run(elf, ch, int_log=log)
    exc = parse_int_log(log.read_text())
    el0 = [e for e in exc if e.get("from") == 0]
    aborts = [e for e in el0 if e["kind"] == "Data Abort"]
    svcs = [e for e in el0 if e["kind"] == "SVC"]
    el1_faults = [e for e in exc if e.get("from") == 1 and e["kind"] != "Hypervisor Call"]
    delf = RAW / "build/k/diag" / T / "debug/tirol-raw"
    dser, _, _ = qemu_run(delf, ch) if delf.is_file() else ("", None, None)
    sp = re.search(r"LAUNCH pid=2 asid=2 pc=0x[0-9a-f]+ sp=0x([0-9a-f]+)", dser)
    dfault = re.search(r"DIAG FAULT launch=2 esr=0x([0-9a-f]+) far=0x([0-9a-f]+)", dser)
    trap = {"exceptions": len(exc), "el0_svc": len(svcs), "el0_data_aborts": len(aborts),
            "el1_faults": el1_faults, "other_el0": [e for e in el0 if e not in aborts + svcs],
            "abort": {k: hex(v) for k, v in aborts[0].items() if isinstance(v, int)} if aborts else None,
            "diag_stack_top": sp and "0x" + sp.group(1), "own_judge": own_judge(ser, ch.hex())}
    ok = (len(aborts) == 1 and len(svcs) == 10 and not el1_faults and not trap["other_el0"]
          and not trap["own_judge"] and qrc == 0)
    if ok:
        ab = aborts[0]
        top = int(sp.group(1), 16) if sp else None
        ok = (ab["esr"] >> 26 == 0x24 and (ab["esr"] & 0x3F) in (4, 5, 6, 7) and top is not None
              and top - 0x8000 <= ab["far"] < top - 0x4000 and ab.get("to") == 1
              and dfault is not None and int(dfault.group(1), 16) == ab["esr"]
              and int(dfault.group(2), 16) == ab["far"])
    check("trap evidence: one EL0 translation abort in the guard page, 10 EL0 SVCs, no kernel fault",
          ok, **trap)

    # diag build: frame and descriptor counts before and after each task (own parse)
    base = re.search(r"DIAG BASELINE frames=(\d+) tables=(\d+)", dser)
    ends = re.findall(r"DIAG END launch=(\d) pid=\d asid=\d svcs=(\d+) released=(\d+) closed=(\d+)"
                      r" left=(\d+) frames=(\d+) tables=(\d+)", dser)
    launches = re.findall(r"DIAG LAUNCH pid=(\d) asid=(\d) .* frames=(\d+) tables=(\d+)", dser)
    check("diag: every task returns frames, tables and descriptors to the baseline",
          base is not None and len(ends) == 3 and len(launches) == 3
          and all(e[4:] == ("0", base.group(1), base.group(2)) and e[3] == "3" for e in ends)
          and all(int(l[2]) > 0 for l in launches) and [l[:2] for l in launches] ==
          [("1", "1"), ("2", "2"), ("3", "3")], baseline=base and base.groups(), ends=ends,
          launches=launches)

    # 5. kernel.md negatives on the real binary
    pay = RAW / "build/payloads"
    mdir = work / "mutants"
    mdir.mkdir()
    negs = {}

    def neg(name, rc_msg, reason, got=None, record=None, serial_has=None):
        rc, msg = rc_msg
        okk = rc != 0 and f" {reason} " in f" {msg} " and (got is None or got in msg)
        negs[name] = {"ok": okk, "runner_rc": rc, "runner": msg, "want_reason": reason}
        if serial_has:
            ser = serial_of(json.loads(record.read_text())) if record.is_file() else ""
            okk = okk and serial_has in ser
            negs[name].update(ok=okk, serial_tail=ser.strip().splitlines()[-2:])
        print(f"{'ok  ' if okk else 'FAIL'} negative {name}: {msg}", flush=True)

    m = mutate(elf, pay / "guard_fault.macho", mdir / "panic.elf",
               lambda b: replace_once(b, MACHO_MAGIC, b"\0\0\0\0"))
    neg("deliberate kernel panic (corrupt Mach-O in the real ELF)",
        t0_qemu(m, mdir / "panic.json"), "panic", record=mdir / "panic.json",
        serial_has="T0 PANIC image")
    m = mutate(elf, pay / "guard_fault.macho", mdir / "hang.elf",
               lambda b: replace_once(b, GUARD_SEQ[-1], B_SELF))
    neg("timeout (task 2 spins forever)", t0_qemu(m, mdir / "hang.json", "--timeout", "8"),
        "timeout")
    m = mutate(elf, pay / "success.macho", mdir / "exit36.elf",
               lambda b: replace_once(b, MOV_X0_37, MOV_X0_36))
    neg("wrong exit code (payload exits 36)", t0_qemu(m, mdir / "exit36.json"), "wrong_status",
        "T0 EXIT 1 36")
    neg("missing terminal record (EXIT 3 dropped from real serial)",
        t0_cmd(mdir / "drop.json", piped(elf, mdir, "drop", "T0 EXIT 3 37")), "missing_terminal")
    neg("forged output (second EXIT 1 injected into real serial)",
        t0_cmd(mdir / "forge.json", piped(elf, mdir, "inject_after", "T0 EXIT 1 37|T0 EXIT 1 37")),
        "duplicate_terminal")
    neg("unexpected panic (panic line injected into real serial)",
        t0_cmd(mdir / "inj-panic.json", piped(elf, mdir, "inject_after",
                                              "T0 START 3|kernel panic: injected")), "panic")
    old = work / "boot-01.json"
    if old.is_file():
        (mdir / "old-serial.txt").write_text(serial_of(json.loads(old.read_text())))
        neg("forged output (replay of boot 1's transcript)",
            t0_cmd(mdir / "replay-old.json", ["cat", str(mdir / "old-serial.txt"), "{challenge}"]),
            "wrong_challenge")
        neg("stale challenge (replay of boot 1, declared stale)",
            t0_cmd(mdir / "stale.json", ["cat", str(mdir / "old-serial.txt"), "{challenge}"],
                   "--stale", str(old)),
            "stale_challenge")

    # privileged page: EL0 load from the kernel image must fault, and the kernel must recover
    m = mutate(elf, pay / "guard_fault.macho", mdir / "priv.elf",
               lambda b: replace_once(b, b"".join(GUARD_SEQ), b"".join(PRIV_SEQ)))
    neg("privileged page (EL0 load from kernel text) not reported as GUARD",
        t0_qemu(m, mdir / "priv.json"), "wrong_status", "T0 FAULT 2 ")
    ch = os.urandom(16)
    ser, qrc, _ = qemu_run(m, ch, int_log=mdir / "priv-int.log")
    want = expected_g1(ch.hex())
    t0l = [l for l in ser.splitlines() if l.startswith("T0 ")]
    pab = [e for e in parse_int_log((mdir / "priv-int.log").read_text())
           if e.get("from") == 0 and e["kind"] == "Data Abort"]
    fault = t0l[5] if len(t0l) > 5 else None
    pok = (len(t0l) == len(want) and t0l[:5] == want[:5] and t0l[6:] == want[6:]
           and fault in ("T0 FAULT 2 PROTECTION", "T0 FAULT 2 UNMAPPED") and len(pab) == 1
           and pab[0].get("far") == KERNEL_TEXT and "panic" not in ser.lower() and qrc == 0)
    negs["privileged page contained and recovered"] = {
        "ok": pok, "fault_record": fault, "el0_abort": pab and {k: hex(v) for k, v in pab[0].items()
                                                                if isinstance(v, int)}}
    print(f"{'ok  ' if pok else 'FAIL'} privileged page contained: {fault}", flush=True)
    check("kernel.md negatives rejected, each for its own reason",
          all(n["ok"] for n in negs.values()), runs=negs)

    # 6. B06's own negative vectors, re-run here
    vec = json.loads((RAW / "vectors/b06-v0.json").read_text())
    bneg = {}
    for r in vec["negatives"]:
        f = r["features"].replace(" ", "_")
        e = RAW / "build/k" / f / T / "debug/tirol-raw"
        arg = ["--expect", r["expect"]] if "expect" in r else \
            ["--expect-file", str(RAW / r["expect_file"])]
        rc, msg = t0_qemu(e, work / f"b06-{r['name']}.json", *arg)
        bneg[r["name"]] = {"ok": rc != 0 and f" {r['reason']} " in f" {msg} " and r["got"] in msg,
                           "runner": msg, "want": r["reason"]}
        if r.get("expect") == "g1-success":
            # negative control for this grader's own judge: a fresh boot of the broken build,
            # judged to the end, must show problems
            ch = os.urandom(16)
            ser, _, _ = qemu_run(e, ch)
            p = own_judge(ser, ch.hex())
            bneg[r["name"]].update(ok=bneg[r["name"]]["ok"] and bool(p), own_judge=p)
    for r in vec["diag_negatives"]:
        f = r["features"].replace(" ", "_")
        rc, out, err = sh([sys.executable, "integration/raw/tools/diag.py", r["scenario"],
                           str(RAW / "build/k" / f / T / "debug/tirol-raw"),
                           "--log", str(work / f"b06-{r['name']}.txt")])
        bneg[r["name"]] = {"ok": rc != 0 and r["message"] in out + err,
                           "diag": (out + err).strip()[-200:], "want": r["message"]}
    check("B06 negative vectors rejected, each for its own reason",
          all(v["ok"] for v in bneg.values()), runs=bneg)

    # 7. corrupted transcripts must not replay
    corrupt = {}
    if old.is_file():
        rec = json.loads(old.read_text())

        def variant(name, fn):
            r = json.loads(json.dumps(rec))
            fn(r)
            p = work / f"corrupt-{name}.json"
            p.write_text(json.dumps(r))
            rc, msg = t0(["replay", str(p)])
            corrupt[name] = {"ok": rc == 3, "replay_rc": rc, "replay": msg[-300:]}

        def flip_exit(r, fix_hash):
            # change the status byte of "T0 EXIT 1 37" (37 -> 36) wherever the chunks split it
            serial = [i for i, e in enumerate(r["events"]) if e[0] == "serial"]
            whole = b"".join(bytes.fromhex(r["events"][i][2]) for i in serial)
            at = whole.index(b"T0 EXIT 1 37\n") + len("T0 EXIT 1 3")
            for i in serial:
                chunk = bytearray.fromhex(r["events"][i][2])
                if at < len(chunk):
                    chunk[at] = ord("6")
                    r["events"][i][2] = chunk.hex()
                    break
                at -= len(chunk)
            if fix_hash:
                r["serial_sha256"] = hashlib.sha256(serial_of(r).encode()).hexdigest()

        variant("exit_code_edited", lambda r: flip_exit(r, False))
        variant("exit_code_edited_hash_fixed", lambda r: flip_exit(r, True))
        variant("challenge_edited", lambda r: r.update(challenge="00" * 16))
        variant("events_dropped", lambda r: r.update(events=r["events"][:-3]))
    check("corrupted transcripts rejected by t0 replay", corrupt and
          all(v["ok"] for v in corrupt.values()), runs=corrupt)

    if a.artifacts and old.is_file():
        write_artifacts(json.loads(old.read_text()), a.artifacts, graded, env)
    return finish(a, graded, env, checks, fails, {"elf_sha256": elf_sha, "boots": boots})


def write_artifacts(rec, outdir, graded, env):
    outdir.mkdir(parents=True, exist_ok=True)
    ser = serial_of(rec)
    head = [f"# Tirol G1 (independent evaluator): one cold boot of B06, serial console (PL011)",
            f"# commit {graded['commit']}  builder {env['builder']}  {env['qemu']}",
            f"# machine virt-8.2, cpu max, 512 MiB, TCG; challenge {rec['challenge']}",
            f"# kernel ELF sha256 {rec['profile'].get('elf_sha256')}",
            f"# serial sha256 {rec['serial_sha256']}; T0 runner verdict {rec['verdict']['class']}"]
    (outdir / "g1-serial.txt").write_text("\n".join(head) + "\n" + ser)
    cast = [json.dumps({"version": 2, "width": 80, "height": 24,
                        "title": f"Tirol G1: B06 cold boot, challenge {rec['challenge']}",
                        "env": {"TERM": "xterm-256color", "SHELL": "/bin/sh"}})]
    cmd = "$ python3 -m qa.runner.t0 qemu integration/raw/build/.../tirol-raw --input-addr 0x41000000\r\n"
    cast.append(json.dumps([0.0, "o", cmd]))
    for ch, t, data in rec["events"]:
        if ch == "serial":
            cast.append(json.dumps([round(0.5 + t, 4), "o",
                                    bytes.fromhex(data).decode(errors="replace").replace("\n", "\r\n")]))
    end = round(0.5 + rec["elapsed_s"], 4)
    cast.append(json.dumps([end, "o", f"\r\n# verdict: {rec['verdict']['class']} "
                                      f"({rec['verdict']['reason']})\r\n"]))
    (outdir / "g1.cast").write_text("\n".join(cast) + "\n")
    for f in ("g1-serial.txt", "g1.cast"):
        assert (outdir / f).stat().st_size < 200 * 1024


def finish(a, graded, env, checks, fails, runs):
    result = {
        "v": 0, "gate": "G1", "title": "Audit synthetic execution", "graded_ticket": "B06",
        "verdict": "pass" if not fails else "fail",
        "scope": "synthetic execution only: original Mach-O payloads at EL0 under QEMU virt-8.2 "
                 "TCG; no compatibility, hardware or performance claim",
        "graded": graded, "environment": env, "failed_checks": fails, "checks": checks, **runs,
    }
    a.out.parent.mkdir(parents=True, exist_ok=True)
    a.out.write_text(json.dumps(result, indent=1) + "\n")
    print(f"G1 verdict: {result['verdict'].upper()} ({len(checks) - len(fails)}/{len(checks)} checks) "
          f"commit {graded['commit'][:12]} builder {env['builder']}")
    return 0 if not fails else 1


if __name__ == "__main__":
    sys.exit(main())
