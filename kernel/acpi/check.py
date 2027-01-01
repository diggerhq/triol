#!/usr/bin/env python3
"""AZ03 guest cases and grading.

Usage: check.py <guest-elf> --stub <AZ02 stub.efi> --firmware <AAVMF code.fd>
                --out <dir> [--report <host report binary>]

Each case boots QEMU virt-8.2 (GICv3, TCG) with AAVMF firmware from a FAT ESP
holding AZ02's UEFI stub and the guest as /TIROL/KERNEL.ELF, through the
reference T0 runner (qa/runner/t0.py; positive cases must end `T0 BOOT 14`,
`T0 END`). The stub hands the guest its boot-info block; the guest takes the
RSDP and memory map from it. AAVMF in ACPI mode publishes no device tree
(`dtb=0x0` in the block), which the grader requires. A case selects its fault
by patching the `ACPIMODE` marker in a copy of the ELF.

The positive case is graded against QEMU's own device tree for the same
machine (dumped by QEMU on the host, never given to the guest): GIC
distributor and redistributor windows, the generic timer interrupts and the
console UART must be what ACPI told the guest. The dump
case captures the tables as an `acpidump` text file, which the host reader
must report identically. Negative cases must stop with the named refusal and
never print T0 BOOT.
"""
import argparse
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from qa.runner import t0  # noqa: E402

MACHINE = os.environ.get("TIROL_MACHINE", "virt-8.2") + ",gic-version=3,virtualization=off,secure=off"
BASE = ["-cpu", "max", "-accel", "tcg", "-m", "512M", "-smp", "1", "-display", "none",
        "-monitor", "none", "-nic", "none", "-no-reboot"]
EXPECTED = ["T0 BOOT 14", "T0 END"]
MARKER = b"ACPIMODEn" + b"\0" * 7
ANSI = re.compile(rb"\x1b\[[0-9;=?]*[A-Za-z]")
HOLE = 0x09040000

# case -> (mode byte, expected refusal name, table signature, address or None)
NEGATIVE = {
    "madt-checksum": ("c", "ACPI_CHECKSUM", "APIC", None),
    "spcr-unmapped": ("u", "SPCR_UNMAPPED", "SPCR", HOLE),
    "gicd-unmapped": ("g", "GICD_UNMAPPED", "APIC", HOLE),
    "rsdp-checksum": ("r", "RSDP_CHECKSUM", "----", None),
}


class Fail(Exception):
    pass


# ---------------------------------------------------------------- device tree

def fdt_nodes(blob):
    """Flattened device tree -> {path: {prop: bytes}} (devicetree spec v0.4, 5.4)."""
    magic, _total, off_struct, off_strings = struct.unpack_from(">IIII", blob, 0)
    if magic != 0xD00DFEED:
        raise Fail("reference DTB: bad magic")
    nodes, stack, i = {}, [], off_struct

    def cstr(at):
        return blob[at:blob.index(b"\0", at)].decode()

    while True:
        (tok,) = struct.unpack_from(">I", blob, i)
        i += 4
        if tok == 1:
            name = cstr(i)
            i = (i + len(name) + 1 + 3) & ~3
            stack.append(name)
            path = "/" + "/".join(s for s in stack if s)
            nodes.setdefault(path, {})
        elif tok == 2:
            stack.pop()
        elif tok == 3:
            ln, nameoff = struct.unpack_from(">II", blob, i)
            i += 8
            path = "/" + "/".join(s for s in stack if s)
            nodes[path][cstr(off_strings + nameoff)] = blob[i:i + ln]
            i = (i + ln + 3) & ~3
        elif tok == 4:
            continue
        elif tok == 9:
            return nodes
        else:
            raise Fail(f"reference DTB: token {tok}")


def cells(b):
    return list(struct.unpack(f">{len(b) // 4}I", b))


def reference(dtb):
    """GIC, timer and console facts from QEMU's DTB (root uses 2+2 cells)."""
    nodes = fdt_nodes(dtb)

    def compat(n, c):
        return c.encode() in nodes[n].get("compatible", b"").split(b"\0")

    def regs(n):
        c = cells(nodes[n]["reg"])
        return [((c[k] << 32) | c[k + 1], (c[k + 2] << 32) | c[k + 3]) for k in range(0, len(c), 4)]

    gic = [n for n in nodes if compat(n, "arm,gic-v3")]
    timer = [n for n in nodes if compat(n, "arm,armv8-timer")]
    stdout = nodes.get("/chosen", {}).get("stdout-path", b"").rstrip(b"\0").decode().split(":")[0]
    if len(gic) != 1 or len(timer) != 1 or stdout not in nodes or not compat(stdout, "arm,pl011"):
        raise Fail("reference DTB: expected one GICv3, one timer and a PL011 stdout-path")
    (gicd, _), (gicr, gicr_len) = regs(gic[0])[:2]
    t = cells(nodes[timer[0]]["interrupts"])
    # Four PPIs (secure, non-secure, virtual, hypervisor): GSIV = 16 + number.
    ppi = [16 + t[k + 1] for k in range(0, 12, 3)]
    uart_irq = cells(nodes[stdout]["interrupts"])
    return {
        "gicd": gicd, "gicr": gicr, "gicr_len": gicr_len,
        "el1_phys": ppi[1], "el1_virt": ppi[2], "el2_phys": ppi[3],
        "uart": regs(stdout)[0][0], "uart_gsiv": 32 + uart_irq[1],
    }


# ---------------------------------------------------------------- transcript

def kv(line):
    return dict(p.split("=", 1) for p in line.split() if "=" in p)


def records(lines):
    """Lines from the first TIROL/T0 record on (firmware chatter before it is ignored)."""
    for k, line in enumerate(lines):
        if line.startswith(("TIROL ", "T0 ")):
            return lines[k:]
    return []


def report_lines(lines):
    keep = ("TIROL ACPI RSDP", "TIROL ACPI TABLE", "TIROL ACPI GIC", "TIROL ACPI TIMER",
            "TIROL ACPI SPCR", "TIROL ACPI DEVICE", "TIROL ACPI NAMESPACE", "TIROL ACPI VMBUS")
    return [line for line in lines if line.startswith(keep)]


def grade_boot(lines, ref, vmbus="absent"):
    """Positive: ACPI facts equal the reference, devices answered, T0 BOOT last."""
    rec = records(lines)
    if not rec:
        raise Fail("no records")
    if any(r.startswith("T0 PANIC") or " FAIL " in r for r in rec):
        raise Fail("refusal in the positive case: " + next(r for r in rec if "PANIC" in r or "FAIL" in r))
    if [r for r in rec if r.startswith("T0 ")] != EXPECTED or rec[-2:] != EXPECTED:
        raise Fail(f"T0 records {[r for r in rec if r.startswith('T0 ')]}, want {EXPECTED} last")

    def one(prefix):
        m = [r for r in rec if r.startswith(prefix)]
        if len(m) != 1:
            raise Fail(f"expected one {prefix!r} line, got {len(m)}")
        return kv(m[0])

    # The hand-off: the RSDP the stub found in the EFI configuration table is
    # the one the guest parsed, and the firmware published no device tree.
    stub = [r.split() for r in rec if r.startswith("TIROL UEFI STUB RSDP ")]
    if len(stub) != 1:
        raise Fail("no AZ02 stub RSDP line: not booted through the UEFI hand-off")
    ho = one("TIROL ACPI HANDOFF ")
    rsdp_line = [r.split() for r in rec if r.startswith("TIROL ACPI RSDP ")]
    if ho.get("dtb") != "0x0" or stub[0][6] != "0x0":
        raise Fail(f"firmware published a device tree (dtb={ho.get('dtb')})")
    if not rsdp_line or int(ho["rsdp"], 16) == 0 \
            or not int(ho["rsdp"], 16) == int(stub[0][4], 16) == int(rsdp_line[0][3], 16):
        raise Fail("RSDP differs between the stub, the hand-off block and the parser")

    gic, tim, spcr, use = (one("TIROL ACPI GIC "), one("TIROL ACPI TIMER "),
                           one("TIROL ACPI SPCR "), one("TIROL ACPI USE "))
    got = {
        "gicd": int(gic["gicd"], 16), "gicr": int(gic["gicr"], 16), "gicr_len": int(gic["gicr_len"], 16),
        "el1_phys": int(tim["el1_phys"]), "el1_virt": int(tim["el1_virt"]), "el2_phys": int(tim["el2_phys"]),
        "uart": int(spcr["base"], 16), "uart_gsiv": int(spcr["gsiv"]),
    }
    diff = {k: (hex(got[k]), hex(ref[k])) for k in ref if got[k] != ref[k]}
    if diff:
        raise Fail(f"ACPI disagrees with the reference (got, want): {diff}")
    if gic["v"] not in ("0", "3", "4") or int(gic["cpus"]) != 1:
        raise Fail(f"GIC version/cpus: {gic}")
    if spcr["type"] != "pl011":
        raise Fail(f"SPCR type {spcr['type']}")
    if int(use["uart"], 16) != got["uart"]:
        raise Fail("console not moved to the SPCR UART")
    for k in ("gicd_pidr2", "gicr_pidr2"):
        if (int(use[k], 16) >> 4) & 0xF not in (3, 4):
            raise Fail(f"{k} {use[k]} is not GICv3/v4")
    if use["gicr_aff"] != use["mpidr_aff"]:
        raise Fail("first redistributor is not the boot CPU's")
    if int(use["cntfrq"]) == 0 or use.get("counter_moves") != "1":
        raise Fail("generic timer not running")
    ns = one("TIROL ACPI NAMESPACE ")
    if int(ns["partial"]) != 0 or int(ns["dropped"]) != 0:
        raise Fail(f"namespace walk incomplete: {ns}")
    vm = [r for r in rec if r.startswith("TIROL ACPI VMBUS ")]
    if vm != [f"TIROL ACPI VMBUS {vmbus}"]:
        raise Fail(f"VMBUS line {vm}, want {vmbus}")
    return got


def grade_negative(lines, name, sig, addr):
    rec = records(lines)
    if any(r.startswith("T0 BOOT") for r in rec):
        raise Fail("booted despite the injected fault")
    fails = [r for r in rec if r.startswith("TIROL ACPI FAIL ")]
    if len(fails) != 1:
        raise Fail(f"expected one refusal line, got {fails}")
    f = fails[0].split()
    if f[3] != name or f[4] != sig or (addr is not None and int(f[5], 16) != addr):
        raise Fail(f"refusal {fails[0]!r}, want {name} {sig} {addr and hex(addr)}")
    if not any(r.startswith("TIROL ACPI HANDOFF ") for r in rec):
        raise Fail("refusal before the hand-off was accepted")
    if not rec or rec[-1] != f"T0 PANIC acpi {name}":
        raise Fail(f"last record {rec[-1] if rec else None!r}, want 'T0 PANIC acpi {name}'")


def dump_to_acpidump(lines):
    """`TIROL ACPI BLOB/HEX` records -> acpidump text, one entry per table address.

    Each BLOB record opens a table and the HEX records after it fill it in
    order. The RSDP comes first, without a BLOB record. A table the XSDT
    lists twice (QEMU's PPTT) is dumped twice and kept once.
    """
    rec = records(lines)
    rsdp = [r for r in rec if r.startswith("TIROL ACPI RSDP ")]
    tables, cur = [], None
    for line in rec:
        p = line.split()
        if line.startswith("TIROL ACPI BLOB "):
            cur = [p[3], int(p[4], 16), int(p[5]), bytearray()]
            tables.append(cur)
        elif line.startswith("TIROL ACPI HEX "):
            if p[3] == "RSDP" and cur is None:
                cur = ["RSDP", int(rsdp[0].split()[3], 16), 36, bytearray()]
                tables.append(cur)
            if cur is None or p[3] != cur[0] or int(p[4]) != len(cur[3]):
                raise Fail(f"dump record out of order: {line[:40]}")
            cur[3] += bytes.fromhex(p[5])
    seen, out, blobs = set(), [], {}
    for sig, a, ln, b in tables:
        if len(b) != ln:
            raise Fail(f"dump {sig}: {len(b)} bytes, header says {ln}")
        if a in seen:
            continue
        seen.add(a)
        blobs.setdefault(sig, b)
        out.append(f"{sig} @ 0x{a:016x}")
        out += [f"    {k:04X}: " + " ".join(f"{x:02X}" for x in b[k:k + 16]) for k in range(0, len(b), 16)]
        out.append("")
    if "RSDP" not in blobs:
        raise Fail("dump has no RSDP")
    return "\n".join(out) + "\n", blobs


# ---------------------------------------------------------------- QEMU

def make_esp(path, stub, kernel):
    subprocess.run(["truncate", "-s", "32M", str(path)], check=True)
    env = {"MTOOLS_SKIP_CHECK": "1", "PATH": os.environ.get("PATH", "")}

    def m(*a):
        subprocess.run(list(a), check=True, env=env, capture_output=True)

    m("mformat", "-i", str(path), "-v", "TIROLESP", "::")
    m("mmd", "-i", str(path), "::/EFI", "::/EFI/BOOT", "::/TIROL")
    m("mcopy", "-i", str(path), str(stub), "::/EFI/BOOT/BOOTAA64.EFI")
    m("mcopy", "-i", str(path), str(kernel), "::/TIROL/KERNEL.ELF")


def patched(elf_bytes, mode):
    """A copy of the guest with its ACPIMODE marker set to `mode`."""
    if elf_bytes.count(MARKER) != 1:
        raise Fail("guest ELF: ACPIMODE marker not found exactly once")
    k = elf_bytes.index(MARKER)
    return elf_bytes[:k + 8] + mode.encode() + elf_bytes[k + 9:]


def run(qemu, a, mode, out, case, timeout=120.0):
    """Boot one case through the T0 runner; returns (lines, runner verdict, seconds)."""
    work = Path(tempfile.mkdtemp(prefix=f"az03-{case}-"))
    try:
        kernel, esp, code, vars_ = (work / n for n in ("kernel.elf", "esp.img", "code.fd", "vars.fd"))
        kernel.write_bytes(patched(Path(a.elf).read_bytes(), mode))
        make_esp(esp, a.stub, kernel)
        code.write_bytes(Path(a.firmware).read_bytes())
        with open(code, "r+b") as f:  # pflash wants exactly 64 MiB
            f.truncate(64 << 20)
        with open(vars_, "wb") as f:
            f.truncate(64 << 20)
        template = [
            qemu, "-machine", MACHINE, *BASE,
            "-drive", f"if=pflash,format=raw,readonly=on,file={code}",
            "-drive", f"if=pflash,format=raw,file={vars_}",
            "-drive", f"if=none,id=esp,format=raw,file={esp}",
            "-device", "virtio-blk-pci,drive=esp",
            # The runner's fresh challenge; unused by this guest.
            "-fw_cfg", f"name=opt/tirol/challenge,file={t0.PLACEHOLDER}",
            "-serial", "stdio",
        ]
        rec_path = Path(out) / f"run-{case}.json"
        if rec_path.exists():
            rec_path.unlink()
        big = 512 * 1024 if mode == "d" else 64 * 1024
        record = t0.run(template, rec_path, expected=EXPECTED, timeout=timeout,
                        profile={"name": "az03-qemu-aavmf", "machine": MACHINE, "ram_mib": 512},
                        limits={"chatter_bytes": big, "serial_bytes": 2 * big})
    finally:
        shutil.rmtree(work, ignore_errors=True)
    serial = b"".join(bytes.fromhex(e[2]) for e in record["events"] if e[0] == "serial")
    text = ANSI.sub(b"", serial).replace(b"\r", b"").decode("ascii", "replace")
    lines = [line.strip() for line in text.split("\n") if line.strip()]
    with open(os.path.join(out, f"serial-{case}.txt"), "w") as f:
        f.write("\n".join(lines) + "\n")
    return lines, record["verdict"], record["elapsed_s"]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("elf")
    ap.add_argument("--stub", required=True, help="AZ02 UEFI stub (.efi)")
    ap.add_argument("--firmware", required=True, help="AAVMF / edk2-aarch64 code image")
    ap.add_argument("--out", required=True)
    ap.add_argument("--report", help="host report binary (examples/report.rs)")
    a = ap.parse_args()
    qemu = os.environ.get("QEMU", "qemu-system-aarch64")
    os.makedirs(a.out, exist_ok=True)
    results, ok = [], True

    dtb = os.path.join(a.out, "reference.dtb")
    subprocess.run([qemu, "-machine", MACHINE + f",dumpdtb={dtb}", *BASE], capture_output=True)
    ref = reference(open(dtb, "rb").read())
    version = subprocess.run([qemu, "--version"], capture_output=True, text=True).stdout.splitlines()[0]

    def case(name, fn):
        nonlocal ok
        try:
            detail = fn()
            results.append({"case": name, "result": "pass", **(detail or {})})
            print(f"PASS {name}")
        except Fail as e:
            ok = False
            results.append({"case": name, "result": "fail", "reason": str(e)})
            print(f"FAIL {name}: {e}")

    def positive(v):
        if v["class"] != "pass":
            raise Fail(f"T0 runner: {v['class']} {v['reason']} {v.get('detail', '')}")

    def boot():
        lines, v, wall = run(qemu, a, "n", a.out, "boot")
        positive(v)
        got = grade_boot(lines, ref)
        return {"wall_s": wall, "t0": v["class"], "facts": {k: hex(v) for k, v in got.items()}}

    def dump():
        lines, v, wall = run(qemu, a, "d", a.out, "dump", timeout=300.0)
        positive(v)
        grade_boot([line for line in lines if not line.startswith(("TIROL ACPI HEX", "TIROL ACPI BLOB"))], ref)
        text, blobs = dump_to_acpidump(lines)
        path = os.path.join(a.out, "qemu-virt.acpidump.txt")
        open(path, "w").write(text)
        detail = {"wall_s": wall, "tables": sorted(blobs)}
        if a.report:
            host = subprocess.run([a.report, path], capture_output=True, text=True)
            if host.returncode != 0:
                raise Fail(f"host reader refused the dump: {host.stdout}{host.stderr}")
            guest = report_lines(records(lines))
            if host.stdout.splitlines() != guest:
                raise Fail("host report over the dump differs from the guest report")
            detail["host_report"] = "identical"
        if shutil.which("iasl"):
            # Independent AML decoder: device count must match the walk.
            d = tempfile.mkdtemp()
            open(os.path.join(d, "dsdt.dat"), "wb").write(bytes(blobs["DSDT"]))
            subprocess.run(["iasl", "-d", "dsdt.dat"], cwd=d, capture_output=True)
            dsl = open(os.path.join(d, "dsdt.dsl")).read()
            n = len(re.findall(r"^\s*Device \(", dsl, re.M))
            ns = kv([r for r in lines if r.startswith("TIROL ACPI NAMESPACE ")][0])
            if n != int(ns["devices"]):
                raise Fail(f"iasl finds {n} devices, the walk {ns['devices']}")
            shutil.copy(os.path.join(d, "dsdt.dsl"), os.path.join(a.out, "qemu-dsdt.dsl"))
            detail["iasl_devices"] = n
        else:
            detail["iasl_devices"] = "skipped (iasl not installed)"
        return detail

    case("boot", boot)
    case("dump", dump)
    for name, (mode, want, sig, addr) in NEGATIVE.items():
        def neg(mode=mode, want=want, sig=sig, addr=addr, name=name):
            lines, v, wall = run(qemu, a, mode, a.out, name)
            if v["class"] == "pass":
                raise Fail("T0 runner passed a negative control")
            grade_negative(lines, want, sig, addr)
            return {"refusal": want, "t0": f"{v['class']}/{v['reason']}", "wall_s": wall}
        case(name, neg)

    with open(os.path.join(a.out, "results.json"), "w") as f:
        json.dump({"ticket": "AZ03", "qemu": version, "machine": MACHINE,
                   "reference": {k: hex(v) for k, v in ref.items()}, "cases": results}, f, indent=1)
        f.write("\n")
    print("CHECK PASS" if ok else "CHECK FAIL")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
