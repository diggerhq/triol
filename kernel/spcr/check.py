#!/usr/bin/env python3
"""AZ04 guest cases and grading.

Usage: check.py <guest-elf> --stub <AZ02 stub.efi> --firmware <AAVMF code.fd> --out <dir>

Each case boots QEMU virt-8.2 (GICv3, TCG) with AAVMF firmware from a FAT ESP
holding AZ02's UEFI stub and the guest as /TIROL/KERNEL.ELF, through the
reference T0 runner (qa/runner/t0.py). The ESP, firmware and reference-DTB
helpers are AZ03's (kernel/acpi/check.py), imported, not copied.

Positive cases: the console is found through SPCR alone. The guest's lines
(`TIROL SPCR ...`, `T0 BOOT 14`, `T0 END`) must appear on the UART SPCR names
and nowhere else. `boot` checks that UART against QEMU's own device tree;
`uart1` moves SPCR to virt's second PL011 (checksum fixed) and wires that
port to the runner, while port 0 (firmware, stub) must carry no guest line.

Negative cases: a broken SPCR ends in one `TIROL ACPI FAIL <NAME> SPCR <addr>`
line and `T0 PANIC spcr <NAME>` on the early console, never silence and
never `T0 BOOT`. A case selects its fault by patching the `SPCRMODE` marker
in a copy of the ELF; the same `u` fault is the positive `uart1` case when a
second UART exists and `spcr-unmapped` when it does not.
"""
import argparse
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from qa.runner import t0  # noqa: E402

_spec = importlib.util.spec_from_file_location("az03_check", ROOT / "kernel/acpi/check.py")
az03 = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(az03)

MACHINE = az03.MACHINE
BASE = az03.BASE
EXPECTED = ["T0 BOOT 14", "T0 END"]
MARKER = b"SPCRMODEn" + b"\0" * 7
UART1, RTC, RAM_LO = 0x09040000, 0x09010000, 0x40000000
GUEST = ("TIROL SPCR ", "TIROL ACPI ", "T0 ")

# case -> (mode byte, expected refusal name, address or None)
NEGATIVE = {
    "wrong-interface": ("t", "SPCR_INTERFACE", None),
    "spcr-checksum": ("c", "ACPI_CHECKSUM", None),
    "spcr-unmapped": ("u", "SPCR_UNMAPPED", UART1),
    "spcr-not-uart": ("r", "SPCR_NOT_UART", RTC),
    "spcr-in-ram": ("m", "SPCR_ADDRESS", RAM_LO),
}


class Fail(Exception):
    pass


def kv(line):
    return dict(p.split("=", 1) for p in line.split() if "=" in p)


def stub_rsdp(lines):
    s = [r.split() for r in lines if r.startswith("TIROL UEFI STUB RSDP ")]
    if len(s) != 1:
        raise Fail("no AZ02 stub RSDP line: not booted through the UEFI hand-off")
    return int(s[0][4], 16), s[0][6]


def grade_boot(console, port0, want_base, ref_uart=None):
    """Positive: guest lines only on the SPCR console, naming that console."""
    rec = az03.records(console)
    if any(r.startswith("T0 PANIC") or " FAIL " in r for r in rec):
        raise Fail("refusal in a positive case: " + next(r for r in rec if "PANIC" in r or " FAIL " in r))
    guest = [r for r in rec if r.startswith(GUEST)]
    if len(guest) != 4 or guest[2:] != EXPECTED:
        raise Fail(f"console lines {guest}, want HANDOFF, CONSOLE, {EXPECTED}")
    if not guest[0].startswith("TIROL SPCR HANDOFF ") or not guest[1].startswith("TIROL SPCR CONSOLE "):
        raise Fail(f"console lines {guest[:2]}")
    ho, con = kv(guest[0]), kv(guest[1])
    rsdp, dtb = stub_rsdp(port0)
    if ho["dtb"] != "0x0" or dtb != "0x0":
        raise Fail(f"firmware published a device tree (dtb={ho['dtb']})")
    if int(ho["rsdp"], 16) != rsdp or rsdp == 0:
        raise Fail("RSDP differs between the stub and the hand-off block")
    base = int(con["base"], 16)
    if base != want_base or con["type"] != "pl011":
        raise Fail(f"console {con['type']} at {hex(base)}, want pl011 at {hex(want_base)}")
    if ref_uart is not None and base != ref_uart:
        raise Fail(f"SPCR console {hex(base)} is not QEMU's stdout-path UART {hex(ref_uart)}")
    if port0 is not console:
        leaked = [r for r in port0 if r.startswith(GUEST)]
        if leaked:
            raise Fail(f"guest lines on the early console: {leaked}")
    return {k: con[k] for k in ("type", "base", "access", "width", "gsiv", "baud", "rev", "table")}


def grade_negative(lines, name, addr):
    """Negative: one named refusal on the early console, then T0 PANIC spcr <NAME>."""
    rec = az03.records(lines)
    if any(r.startswith(("T0 BOOT", "TIROL SPCR ")) for r in rec):
        raise Fail("console selected despite the injected fault")
    fails = [r for r in rec if r.startswith("TIROL ACPI FAIL ")]
    if len(fails) != 1:
        raise Fail(f"expected one refusal line, got {fails}")
    f = fails[0].split()
    if f[3] != name or f[4] != "SPCR" or (addr is not None and int(f[5], 16) != addr):
        raise Fail(f"refusal {fails[0]!r}, want {name} SPCR {addr and hex(addr)}")
    stub_rsdp(lines)
    if rec[-1] != f"T0 PANIC spcr {name}":
        raise Fail(f"last record {rec[-1]!r}, want 'T0 PANIC spcr {name}'")
    return fails[0]


def patched(elf_bytes, mode):
    if elf_bytes.count(MARKER) != 1:
        raise Fail("guest ELF: SPCRMODE marker not found exactly once")
    k = elf_bytes.index(MARKER)
    return elf_bytes[:k + 8] + mode.encode() + elf_bytes[k + 9:]


def clean(raw):
    text = az03.ANSI.sub(b"", raw).replace(b"\r", b"").decode("ascii", "replace")
    return [line.strip() for line in text.split("\n") if line.strip()]


def run(qemu, a, mode, case, uart1=False, timeout=120.0):
    """Boot one case; returns (runner lines, port-0 lines, verdict, seconds).

    With `uart1`, port 0 goes to a file and the second UART to the runner.
    """
    work = Path(tempfile.mkdtemp(prefix=f"az04-{case}-"))
    try:
        kernel, esp, code, vars_, port0 = (work / n for n in
                                           ("kernel.elf", "esp.img", "code.fd", "vars.fd", "port0.txt"))
        kernel.write_bytes(patched(Path(a.elf).read_bytes(), mode))
        az03.make_esp(esp, a.stub, kernel)
        code.write_bytes(Path(a.firmware).read_bytes())
        with open(code, "r+b") as f:  # pflash wants exactly 64 MiB
            f.truncate(64 << 20)
        with open(vars_, "wb") as f:
            f.truncate(64 << 20)
        serial = ["-serial", f"file:{port0}", "-serial", "stdio"] if uart1 else ["-serial", "stdio"]
        template = [
            qemu, "-machine", MACHINE, *BASE,
            "-drive", f"if=pflash,format=raw,readonly=on,file={code}",
            "-drive", f"if=pflash,format=raw,file={vars_}",
            "-drive", f"if=none,id=esp,format=raw,file={esp}",
            "-device", "virtio-blk-pci,drive=esp",
            # The runner's fresh challenge; unused by this guest.
            "-fw_cfg", f"name=opt/tirol/challenge,file={t0.PLACEHOLDER}",
            *serial,
        ]
        rec_path = Path(a.out) / f"run-{case}.json"
        if rec_path.exists():
            rec_path.unlink()
        record = t0.run(template, rec_path, expected=EXPECTED, timeout=timeout,
                        profile={"name": "az04-qemu-aavmf", "machine": MACHINE, "ram_mib": 512})
        lines = clean(b"".join(bytes.fromhex(e[2]) for e in record["events"] if e[0] == "serial"))
        p0 = clean(port0.read_bytes()) if uart1 else lines
    finally:
        shutil.rmtree(work, ignore_errors=True)
    Path(a.out, f"serial-{case}.txt").write_text("\n".join(lines) + "\n")
    if uart1:
        Path(a.out, f"serial-{case}-port0.txt").write_text("\n".join(p0) + "\n")
    return lines, p0, record["verdict"], record["elapsed_s"]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("elf")
    ap.add_argument("--stub", required=True, help="AZ02 UEFI stub (.efi)")
    ap.add_argument("--firmware", required=True, help="AAVMF / edk2-aarch64 code image")
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    qemu = os.environ.get("QEMU", "qemu-system-aarch64")
    os.makedirs(a.out, exist_ok=True)
    results, ok = [], True

    dtb = os.path.join(a.out, "reference.dtb")
    subprocess.run([qemu, "-machine", MACHINE + f",dumpdtb={dtb}", *BASE], capture_output=True)
    ref = az03.reference(open(dtb, "rb").read())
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

    def positive(mode, name, want, uart1, ref_uart):
        lines, p0, v, wall = run(qemu, a, mode, name, uart1=uart1)
        if v["class"] != "pass":
            raise Fail(f"T0 runner: {v['class']} {v['reason']} {v.get('detail', '')}")
        return {"console": grade_boot(lines, p0, want, ref_uart), "t0": v["class"], "wall_s": wall}

    case("boot", lambda: positive("n", "boot", ref["uart"], False, ref["uart"]))
    case("uart1", lambda: positive("u", "uart1", UART1, True, None))
    for name, (mode, want, addr) in NEGATIVE.items():
        def neg(mode=mode, want=want, addr=addr, name=name):
            lines, _, v, wall = run(qemu, a, mode, name)
            if v["class"] == "pass":
                raise Fail("T0 runner passed a negative control")
            line = grade_negative(lines, want, addr)
            return {"refusal": line, "t0": f"{v['class']}/{v['reason']}", "wall_s": wall}
        case(name, neg)

    with open(os.path.join(a.out, "results.json"), "w") as f:
        json.dump({"ticket": "AZ04", "qemu": version, "machine": MACHINE,
                   "reference_uart": hex(ref["uart"]), "cases": results}, f, indent=1)
        f.write("\n")
    print("CHECK PASS" if ok else "CHECK FAIL")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
