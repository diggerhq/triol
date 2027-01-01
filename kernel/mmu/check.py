#!/usr/bin/env python3
"""B01 MMU checks: run the link harness under QEMU and validate its serial transcript.

Stdlib only. The guest reports each check as PASS or FAIL, but the checker does not
take its word: it recomputes what every hardware translation (AT) and every EL0
exception should have been from the recorded permissions, the architecture's fault
codes and the ELF symbols, and rejects anything else. See README.md.
"""
import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import re
import selectors
import struct
import subprocess
import sys
import time

KOFF = 0xFFFF_8000_0000_0000
PAGE = 1 << 14
LIMIT = 1 << 16

# Check names and how often each appears in a clean run.
EXPECTED = Counter({
    "high-half": 1, "idmap-gone": 1, "kwalk": 48, "kunmapped": 4, "kernel-wx": 1,
    "uwalk": 12, "text-alias-ro": 1, "alias-scan": 1, "alias-scan-negative": 1,
    "exec-text+read-text": 1, "write-data": 1, "read-data": 1, "write-stack": 1,
    "exec-data": 1, "write-text": 1, "guard": 1, "unmapped-l2": 1, "unmapped-l1": 1,
    "kernel-data": 1, "kernel-uart": 1, "kernel-text": 1, "protect-then-write": 1,
    "protect-then-read": 1, "icache-before": 1, "icache-after": 1,
    "text-alias-ro-after-write": 1, "asid2-text": 1, "asid2-no-data": 1, "asid1-text": 1,
    "unmap-then-read": 1, "rollback": 4, "after-rollback": 1, "alias-scan-2": 1,
    "clean": 1, "text-alias-rw-after-release": 1, "alias-scan-final": 1,
})

# Negative builds and the exact checks each must fail.
NEGATIVE = {
    "skip-tlbi": Counter({"protect-then-write": 1}),
    "keep-alias": Counter({"text-alias-ro": 1, "alias-scan": 1,
                           "text-alias-ro-after-write": 1, "alias-scan-2": 1}),
}

# EL0 probes: (exception class, fault status code, WnR) the architecture must report.
# 0x15 SVC from AArch64 (the probe finished), 0x20 instruction abort from EL0,
# 0x24 data abort from EL0; FSC 0x05/0x06/0x07 translation L1/L2/L3, 0x0f permission L3.
SVC, IABT, DABT = 0x15, 0x20, 0x24
PROBES = {
    "exec-text+read-text": (SVC, 0, 0), "write-data": (SVC, 0, 0), "read-data": (SVC, 0, 0),
    "write-stack": (SVC, 0, 0), "exec-data": (IABT, 0x0F, 0), "write-text": (DABT, 0x0F, 1),
    "guard": (DABT, 0x07, 0), "unmapped-l2": (DABT, 0x06, 0), "unmapped-l1": (DABT, 0x05, 0),
    "kernel-data": (DABT, 0x0F, 0), "kernel-uart": (DABT, 0x0F, 1), "kernel-text": (IABT, 0x0F, 0),
    "protect-then-write": (DABT, 0x0F, 1), "protect-then-read": (SVC, 0, 0),
    "icache-before": (SVC, 0, 0), "icache-after": (SVC, 0, 0), "asid2-text": (SVC, 0, 0),
    "asid2-no-data": (DABT, 0x07, 0), "asid1-text": (SVC, 0, 0),
    "unmap-then-read": (DABT, 0x07, 0), "after-rollback": (DABT, 0x05, 0),
}
PROBE_X1 = {"write-data": 0x5A, "read-data": 0x5A, "protect-then-read": 0x5A,
            "icache-before": 1, "icache-after": 2, "asid1-text": 2, "asid2-text": 3}

# Software permission -> which of EL1 read, EL1 write, EL0 read/write AT must allow.
ALLOW = {
    "k-r": {"e1r"}, "k-rx": {"e1r"}, "k-rw": {"e1r", "e1w"}, "k-dev": {"e1r", "e1w"},
    "u-rx": {"e0r", "e1r"}, "u-rw": {"e0r", "e0w", "e1r"}, "none": set(),
}
KMAP_PERM = {"dtb": "k-r", "text": "k-rx", "rodata": "k-r", "rw": "k-rw", "stack": "k-rw",
             "input": "k-r", "free": "k-rw", "console": "k-dev", "boot-idmap": "k-rx"}
SYMBOLS = ["__boot_start", "__text_end", "__rodata_end", "__rw_end", "__stack_bottom", "__stack_top"]

CHECK = re.compile(r"^MMU CHECK (\S+) (PASS|FAIL)(?: (.*))?$")
AT = r"at=(ok:0x[0-9a-f]+|fault:0x[0-9a-f]{2})"
WALK = re.compile(r"^(\S+) (0x[0-9a-f]+) (e0r|e0w|e1r|e1w) " + AT + r" sw=(\S+)$")
KUNMAPPED = re.compile(r"^(\S+) (0x[0-9a-f]+) " + AT + r"$")
PROBE = re.compile(r"^ec=(0x[0-9a-f]+) fsc=(0x[0-9a-f]+) wnr=([01]) far=(0x[0-9a-f]+) "
                   r"elr=(0x[0-9a-f]+) x1=(0x[0-9a-f]+)$")
KMAP = re.compile(r"^MMU KMAP (\S+) (0x[0-9a-f]+) (0x[0-9a-f]+) (\S+) (ttbr[01])$")
SPAN = re.compile(r"^TIROL SPAN (\S+) 0x([0-9a-f]{16}) 0x([0-9a-f]{16})$")


class CheckError(Exception):
    pass


def need(ok, msg):
    if not ok:
        raise CheckError(msg)


def elf_symbols(data):
    """Return {name: value} for the symbols in SYMBOLS from an ELF64 little-endian file."""
    need(data[:4] == b"\x7fELF" and data[4] == 2 and data[5] == 1, "not an ELF64 LE file")
    shoff, = struct.unpack_from("<Q", data, 40)
    shentsize, shnum = struct.unpack_from("<HH", data, 58)
    need(shentsize == 64, "bad section header size")
    secs = [struct.unpack_from("<IIQQQQIIQQ", data, shoff + i * 64) for i in range(shnum)]
    out = {}
    for s in secs:
        if s[1] != 2:  # SHT_SYMTAB
            continue
        strtab = secs[s[6]]
        for off in range(s[4], s[4] + s[5], 24):
            name_off, = struct.unpack_from("<I", data, off)
            value, = struct.unpack_from("<Q", data, off + 8)
            start = strtab[4] + name_off
            name = data[start:data.index(b"\0", start)].decode()
            if name in SYMBOLS:
                out[name] = value
    need(set(out) == set(SYMBOLS), f"symbols missing: {sorted(set(SYMBOLS) - set(out))}")
    return out


def parse(text):
    """Split a transcript into its records; raise on anything incomplete or unexpected."""
    lines = text.replace("\r\n", "\n").split("\n")
    while lines and (lines[-1] == "" or lines[-1].startswith("qemu-system-aarch64: terminating")):
        lines.pop()
    need(lines[:2] == ["TIROL BOOT", "MMU BOOTSTRAP"], f"bad prefix {lines[:2]!r}")
    for line in lines:
        need(not line.startswith(("TIROL PANIC", "TIROL FAIL")), f"guest stopped: {line}")
    m = re.fullmatch(r"MMU END fails=(\d+)", lines[-1])
    need(m is not None, f"no MMU END, last line {lines[-1:]!r}")
    need(sum(1 for line in lines if line.startswith("MMU END")) == 1, "more than one MMU END")
    rec = {"fails": int(m.group(1)), "checks": [], "kmap": [], "spans": {}, "lines": lines}
    for line in lines:
        if line.startswith("MMU CHECK"):
            c = CHECK.match(line)
            need(c is not None, f"malformed check: {line}")
            rec["checks"].append((c.group(1), c.group(2), c.group(3) or ""))
        elif line.startswith("MMU KMAP"):
            k = KMAP.match(line)
            need(k is not None, f"malformed KMAP: {line}")
            rec["kmap"].append((k.group(1), int(k.group(2), 16), int(k.group(3), 16), k.group(4), k.group(5)))
        elif line.startswith("TIROL SPAN"):
            s = SPAN.match(line)
            need(s is not None, f"malformed SPAN: {line}")
            rec["spans"][s.group(1)] = (int(s.group(2), 16), int(s.group(3), 16))
        elif line.startswith("MMU ON"):
            on = re.fullmatch(r"MMU ON pc=(0x[0-9a-f]+) tcr=(0x[0-9a-f]+) mair=(0x[0-9a-f]+) sctlr=(0x[0-9a-f]+)", line)
            need(on is not None, f"malformed MMU ON: {line}")
            rec["on"] = [int(g, 16) for g in on.groups()]
        elif line.startswith("MMU KTABLES"):
            kt = re.fullmatch(r"MMU KTABLES pages=(\d+) pool_tables=(\d+) guard=(0x[0-9a-f]+)", line)
            need(kt is not None, f"malformed KTABLES: {line}")
            rec["kpages"], rec["guard"] = int(kt.group(1)), int(kt.group(3), 16)
        elif line.startswith("TIROL RAM_MIB"):
            rec["ram_mib"] = int(line.split()[-1])
    for key in ("on", "kpages", "ram_mib"):
        need(key in rec, f"record {key} missing")
    return rec


def check_registers(rec):
    pc, tcr, mair, sctlr = rec["on"]
    need(pc >= KOFF, f"MMU ON printed from low pc {pc:#x}")
    field = lambda v, lo, n: (v >> lo) & ((1 << n) - 1)  # noqa: E731
    need(field(tcr, 0, 6) == 17 and field(tcr, 16, 6) == 17, "TCR T0SZ/T1SZ not 17 (47-bit VA)")
    need(field(tcr, 14, 2) == 0b10 and field(tcr, 30, 2) == 0b01, "TCR TG0/TG1 not 16 KiB")
    need(field(tcr, 7, 1) == 0 and field(tcr, 23, 1) == 0, "TCR EPD0/EPD1 disables a walk")
    need(field(tcr, 22, 1) == 0, "TCR A1 set: ASID must come from TTBR0")
    need(mair & 0xFF == 0xFF and (mair >> 8) & 0xFF == 0x04, f"MAIR {mair:#x}: want normal WB, Device-nGnRE")
    for bit, name in ((0, "M"), (2, "C"), (12, "I"), (19, "WXN")):
        need(sctlr >> bit & 1, f"SCTLR.{name} clear")
    need(not sctlr >> 1 & 1, "SCTLR.A set")


def check_kmap(rec, symbols):
    """The kernel map matches the A01 spans and the linker symbols, with no W+X region."""
    spans, ram = rec["spans"], rec["spans"].get("ram")
    need(ram is not None and ram[1] - ram[0] == rec["ram_mib"] << 20, "RAM span does not match TIROL RAM_MIB")
    names = [k[0] for k in rec["kmap"]]
    need(sorted(names) == sorted(KMAP_PERM), f"KMAP regions {names}")
    km = {k[0]: k for k in rec["kmap"]}
    for name, lo, hi, perm, ttbr in rec["kmap"]:
        need(lo % PAGE == 0 and hi % PAGE == 0 and lo < hi, f"KMAP {name} not page-aligned")
        need(perm == KMAP_PERM[name], f"KMAP {name} perm {perm}")
        need((ttbr == "ttbr0") == (name == "boot-idmap"), f"KMAP {name} in {ttbr}")
    for name, span in (("dtb", "dtb_reserved"), ("stack", "stack"), ("input", "input"), ("free", "free")):
        need(km[name][1:3] == spans[span], f"KMAP {name} differs from A01 span {span}")
    console = spans["console"]
    need(km["console"][1] == console[0] and km["console"][2] >= console[1], "console map misses the UART span")
    kernel = spans["kernel"]
    s = {k: v - KOFF for k, v in symbols.items()}
    need(km["text"][1:3] == (s["__boot_start"], s["__text_end"]), "KMAP text differs from ELF symbols")
    need(km["rodata"][1:3] == (s["__text_end"], s["__rodata_end"]), "KMAP rodata differs from ELF symbols")
    need(km["rw"][1:3] == (s["__rodata_end"], s["__rw_end"]), "KMAP rw differs from ELF symbols")
    need(km["stack"][1:3] == (s["__stack_bottom"], s["__stack_top"]), "KMAP stack differs from ELF symbols")
    need(km["boot-idmap"][1:3] == (s["__boot_start"], s["__boot_start"] + PAGE), "boot-idmap is not one page")
    need(kernel == (s["__boot_start"], s["__stack_bottom"]), "A01 kernel span differs from the ELF")
    guard = s["__rw_end"]
    need(rec.get("guard") == guard and s["__stack_bottom"] - guard == PAGE, "stack guard is not one page")
    high = [k for k in rec["kmap"] if k[4] == "ttbr1"]
    for name, lo, hi, _, _ in high:
        need(not lo <= guard < hi, f"guard page inside KMAP {name}")
        for other in high:
            need(other[0] == name or other[2] <= lo or other[1] >= hi, f"KMAP {name} overlaps {other[0]}")
    pages = sum((hi - lo) // PAGE for _, lo, hi, _, t in rec["kmap"] if t == "ttbr1")
    need(rec["kpages"] == pages, f"KTABLES pages {rec['kpages']} != {pages} from KMAP")


def expect_at(name, va, acc, at, sw, kernel):
    allowed = acc in ALLOW[sw] and sw != "none"
    if at.startswith("ok:"):
        need(allowed, f"{name} {acc} at {va:#x} allowed by hardware for {sw}")
        pa = int(at[3:], 16)
        if kernel:
            need(pa == va - KOFF, f"{name} {va:#x} translates to {pa:#x}, not the linear PA")
        return pa
    fsc = int(at[6:], 16)
    need(not allowed, f"{name} {acc} at {va:#x} faulted {fsc:#x} for {sw}")
    want = 0x07 if sw == "none" else 0x0F
    need(fsc == want, f"{name} {acc} at {va:#x} fault {fsc:#x}, want {want:#x}")
    return None


def check_walks(rec):
    km = {k[0]: k for k in rec["kmap"]}
    kwalk = [c for c in rec["checks"] if c[0] == "kwalk"]
    seen = set()
    for _, _, detail in kwalk:
        w = WALK.match(detail)
        need(w is not None, f"malformed kwalk {detail}")
        region, va, acc, at, sw = w.group(1), int(w.group(2), 16), w.group(3), w.group(4), w.group(5)
        lo, hi = km[region][1] + KOFF, km[region][2] + KOFF
        need(lo <= va < hi and sw == KMAP_PERM[region], f"kwalk {region} {va:#x} outside or mislabelled")
        expect_at(region, va, acc, at, sw, True)
        seen.add((region, acc))
    need(len({r for r, _ in seen}) == len(KMAP_PERM) - 1, "kwalk does not cover every high region")
    user = {}
    for _, _, detail in (c for c in rec["checks"] if c[0] == "uwalk"):
        w = WALK.match(detail)
        need(w is not None, f"malformed uwalk {detail}")
        region, va, acc, at, sw = w.group(1), int(w.group(2), 16), w.group(3), w.group(4), w.group(5)
        need(va < KOFF, f"user page {va:#x} in the kernel half")
        want = {"text": "u-rx", "data": "u-rw", "stack": "u-rw", "guard": "none"}[region]
        need(sw == want, f"uwalk {region} is {sw}")
        pa = expect_at(region, va, acc, at, sw, False)
        if pa is not None:
            need(user.setdefault(region, pa) == pa, f"uwalk {region} translates two ways")
    need(set(user) == {"text", "data", "stack"} and len(set(user.values())) == 3, "user pages share frames")
    for _, _, detail in (c for c in rec["checks"] if c[0] == "kunmapped"):
        k = KUNMAPPED.match(detail)
        need(k is not None and k.group(3).startswith("fault:"), f"kunmapped {detail} is mapped")
        need(int(k.group(3)[6:], 16) in (0x05, 0x06, 0x07), f"kunmapped {detail}: not a translation fault")
    guard = [c for c in rec["checks"] if c[0] == "kunmapped" and c[2].startswith("stack-guard ")]
    need(len(guard) == 1 and int(guard[0][2].split()[1], 16) == rec["guard"] + KOFF, "kernel stack guard not probed")


def check_probes(rec):
    got = {}
    for name, _, detail in rec["checks"]:
        if name not in PROBES:
            continue
        p = PROBE.match(detail)
        need(p is not None, f"malformed probe {name}: {detail}")
        ec, fsc, wnr, far, elr, x1 = (int(g, 16) for g in p.groups())
        want = PROBES[name]
        if want[0] == SVC:
            need(ec == SVC, f"{name}: EL0 code did not finish (ec {ec:#x} fsc {fsc:#x})")
        else:
            need((ec, fsc, wnr) == want, f"{name}: ec {ec:#x} fsc {fsc:#x} wnr {wnr}, want {want}")
            need(far != 0, f"{name}: no fault address")
        if name in PROBE_X1:
            need(x1 == PROBE_X1[name], f"{name}: x1 {x1:#x}, want {PROBE_X1[name]:#x}")
        if name.startswith("kernel-"):
            need(far >= KOFF, f"{name}: fault address {far:#x} is not a kernel address")
        got[name] = (ec, far, elr)
    need(set(got) == set(PROBES), f"probes missing: {sorted(set(PROBES) - set(got))}")


def check_cleanup(rec):
    detail = {n: d for n, _, d in rec["checks"]}
    for _, _, d in (c for c in rec["checks"] if c[0] == "rollback"):
        m = re.fullmatch(r"(table|frame)@(\d) r=Err\(OutOfMemory\) frames=(\d+)/(\d+) tables=(\d+)/(\d+) at=fault:0x0([5-7])", d)
        need(m is not None, f"rollback {d}")
        need(m.group(3) == m.group(4) and m.group(5) == m.group(6), f"rollback leaked: {d}")
    points = sorted(re.match(r"\S+", d).group(0) for n, _, d in rec["checks"] if n == "rollback")
    need(points == ["frame@0", "frame@1", "table@0", "table@1"], f"rollback points {points}")
    need(re.fullmatch(r"frames=0 tables=0 asids=0 exec=\d+->0", detail["clean"]) is not None,
         f"cleanup left state: {detail['clean']}")
    need(detail["text-alias-ro"].endswith("e1w=fault:0x0f"), "kernel alias of user text writable")
    need("e1w=ok:" in detail["text-alias-rw-after-release"], "alias not restored after release")
    need(detail["alias-scan-negative"].startswith("injected=") and "Alias" in detail["alias-scan-negative"],
         "injected writable alias not detected")
    wx = re.fullmatch(r"pages=(\d+) user=0", detail["kernel-wx"])
    need(wx is not None and int(wx.group(1)) == rec["kpages"], "kernel W^X scan incomplete")


def validate(rec, symbols, failing=None):
    """failing: Counter of the checks that must FAIL (a negative build); None for clean."""
    failing = failing or Counter()
    names = Counter(n for n, _, _ in rec["checks"])
    need(names == EXPECTED, f"check set differs: +{dict(names - EXPECTED)} -{dict(EXPECTED - names)}")
    failed = Counter(n for n, r, _ in rec["checks"] if r == "FAIL")
    need(failed == failing, f"failed {dict(failed)}, want {dict(failing)}")
    need(rec["fails"] == sum(failing.values()), f"MMU END fails={rec['fails']}")
    check_registers(rec)
    check_kmap(rec, symbols)
    if not failing:
        check_walks(rec)
        check_probes(rec)
        check_cleanup(rec)


def qemu_command(elf, ram):
    return [os.environ.get("QEMU", "qemu-system-aarch64"),
            "-machine", os.environ.get("TIROL_MACHINE", "virt-8.2") + ",gic-version=3,virtualization=off,secure=off",
            "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", f"{ram}M",
            "-display", "none", "-monitor", "none", "-serial", "stdio",
            "-nic", "none", "-no-reboot", "-kernel", str(elf)]


TERMINAL = re.compile(r"^(MMU END fails=\d+|TIROL PANIC.*|TIROL FAIL.*)\r?\n", re.M)


def boot(cmd, timeout=120):
    """Serial text up to the first terminal line, bounded in time and size."""
    deadline = time.monotonic() + timeout
    serial, err = bytearray(), bytearray()
    with subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, bufsize=0) as proc:
        try:
            with selectors.DefaultSelector() as sel:
                sel.register(proc.stdout, selectors.EVENT_READ, serial)
                sel.register(proc.stderr, selectors.EVENT_READ, err)
                while True:
                    left = deadline - time.monotonic()
                    need(left > 0, f"timeout | serial tail {bytes(serial[-400:])!r} | stderr {bytes(err)!r}")
                    need(bool(sel.get_map()), f"QEMU exited | serial tail {bytes(serial[-400:])!r} | stderr {bytes(err)!r}")
                    for key, _ in sel.select(left):
                        chunk = os.read(key.fd, 4096)
                        if not chunk:
                            sel.unregister(key.fileobj)
                            continue
                        key.data.extend(chunk)
                        need(len(key.data) <= LIMIT, "output limit exceeded")
                    text = serial.decode("ascii", "replace")
                    if TERMINAL.search(text):
                        time.sleep(0.3)
                        for key, _ in sel.select(0):
                            key.data.extend(os.read(key.fd, 4096))
                        return serial.decode("ascii", "replace")
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()


def run_cases(elfs, out):
    """elfs: {"clean": path, "skip-tlbi": path, "keep-alias": path}."""
    results = []
    symbols = elf_symbols(Path(elfs["clean"]).read_bytes())

    def case(name, elf, ram, failing):
        try:
            text = boot(qemu_command(elf, ram))
            (out / f"serial-{name}.txt").write_text(text)
            validate(parse(text), elf_symbols(Path(elf).read_bytes()), failing)
            results.append({"case": name, "result": "pass"})
        except CheckError as exc:
            results.append({"case": name, "result": "fail", "error": str(exc)[:600]})
        print(f"{results[-1]['result'].upper():4} {name}", flush=True)

    need(bool(symbols), "no symbols")
    case("clean-256", elfs["clean"], 256, None)
    case("clean-512", elfs["clean"], 512, None)
    for name, failing in NEGATIVE.items():
        case(f"negative-{name}", elfs[name], 512, failing)
    (out / "results.json").write_text(json.dumps(results, indent=2) + "\n")
    return all(r["result"] == "pass" for r in results)


def environment(elfs):
    def sh(*cmd):
        try:
            return subprocess.run(cmd, capture_output=True, text=True, timeout=20).stdout.strip()
        except OSError as exc:
            return f"unavailable: {exc}"
    return {
        "rustc": sh("rustc", "-Vv"), "cargo": sh("cargo", "-V"), "python": sys.version.split()[0],
        "qemu": sh(os.environ.get("QEMU", "qemu-system-aarch64"), "--version"),
        "os": sh("sh", "-c", ". /etc/os-release; echo $PRETTY_NAME"), "host_arch": os.uname().machine,
        "board": os.environ.get("TIROL_MACHINE", "virt-8.2"), "cpu": "max (TCG)",
        "elf_sha256": {k: hashlib.sha256(Path(p).read_bytes()).hexdigest() for k, p in elfs.items()},
    }


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("clean", type=Path, help="tirol-mmu release build, default features")
    ap.add_argument("skip_tlbi", type=Path, help="tirol-mmu built with --features skip-tlbi")
    ap.add_argument("keep_alias", type=Path, help="tirol-mmu built with --features keep-alias")
    ap.add_argument("--out", type=Path, default=Path("build/b01-evidence"))
    args = ap.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    elfs = {"clean": args.clean, "skip-tlbi": args.skip_tlbi, "keep-alias": args.keep_alias}
    (args.out / "environment.json").write_text(json.dumps(environment(elfs), indent=2) + "\n")
    sys.exit(0 if run_cases(elfs, args.out) else 1)


if __name__ == "__main__":
    main()
