#!/usr/bin/env python3
"""A01-1 UEFI checks: boot tirol-boot through AZ02's UEFI stub under QEMU virt + AAVMF.

Stdlib only. Each case builds a fresh FAT ESP (mtools) holding \\EFI\\BOOT\\BOOTAA64.EFI
(the AZ02 stub) and \\TIROL\\KERNEL.ELF (a tirol-boot build), boots AAVMF in ACPI mode
and reads the serial console up to the first terminal record.

Positive cases (layout-record build, 512 and 1024 MiB) are graded here, independently
of the kernel code:
- the RSDP the stub saw before ExitBootServices equals the one the kernel reports
  (early `TIROL UEFI RSDP` line and the record line); it is nonzero and there is no DTB;
- the block address and system table equal the stub's, the kernel image equals the
  stub's load span and the ELF's PT_LOAD segments;
- the v0 boot record is well formed: spans aligned, inside RAM, not overlapping, the
  DTB span is the block, the free range holds none of the RSDP, system table or
  block, and the input page holds the fresh bytes the host loaded.

Negative cases must end in one named `TIROL FAIL UEFI_*` line with no READY or
LAYOUT record: a block with a corrupted magic, RSDP checksum or system-table CRC
(kernel tamper builds), and AZ02's negative stubs (boot services still live, stale
map key, stale map).

Usage: check_uefi.py --firmware CODE.fd --stub EFI LAYOUT_ELF
                     [--tamper NAME=ELF:TERMINAL ...] [--neg-stub NAME=EFI:TERMINAL ...]
                     [--out DIR]
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check  # noqa: E402
from check import CheckError, PAGE, RAM_BASE, INPUT_BASE, UART  # noqa: E402

HEX = r"0x[0-9a-f]+"
MACHINE = "virt-8.2,gic-version=3,virtualization=off,secure=off"


def n(x):
    return int(x, 16)


def one(lines, pattern):
    hits = [m for m in (re.fullmatch(pattern, line) for line in lines) if m]
    if len(hits) != 1:
        raise CheckError(f"expected one line matching {pattern!r}, got {len(hits)}")
    return hits[0]


def split(text):
    """Return (stub lines, kernel lines): kernel lines start at the first TIROL BOOT."""
    lines = [line.removesuffix("\r") for line in text.split("\n")]
    if "TIROL BOOT" not in lines:
        raise CheckError("kernel never printed TIROL BOOT")
    at = lines.index("TIROL BOOT")
    stub = [line for line in lines[:at] if line.startswith("TIROL UEFI STUB")]
    kernel = lines[at:]
    while kernel and kernel[-1] == "":
        kernel.pop()
    return stub, kernel


def grade_positive(text, challenge_hex, ram_mib, loads):
    """Grade a positive transcript. Returns a summary dict or raises CheckError."""
    stub, kernel = split(text)
    s_rsdp = one(stub, rf"TIROL UEFI STUB RSDP ({HEX}) DTB ({HEX}) ST ({HEX})")
    s_kernel = one(stub, rf"TIROL UEFI STUB KERNEL ({HEX})-({HEX}) entry ({HEX})")
    s_block = one(stub, rf"TIROL UEFI STUB BLOCK ({HEX}) pages (\d+)")
    if n(s_rsdp[1]) == 0:
        raise CheckError("the stub found no RSDP: not an ACPI boot")
    if n(s_rsdp[2]) != 0:
        raise CheckError(f"firmware installed a DTB ({s_rsdp[2]}): not an ACPI-only boot")
    if kernel[:2] != check.PREFIX or kernel[-1] != "TIROL READY":
        raise CheckError(f"kernel transcript does not run BOOT..READY: {kernel[:3]} .. {kernel[-1:]}")
    early = re.fullmatch(rf"TIROL UEFI RSDP ({HEX})", kernel[2])
    if not early:
        raise CheckError(f"third kernel line is not the early RSDP line: {kernel[2]!r}")
    block = one(kernel, rf"TIROL UEFI BLOCK 0x([0-9a-f]{{16}}) 0x([0-9a-f]{{16}}) st=({HEX}) "
                        rf"key=({HEX}) ebs_attempts=([1-9]\d*) fdt=({HEX})")
    rsdp = one(kernel, rf"TIROL UEFI RSDP ({HEX}) rev=(\d+) rsdt=({HEX}) xsdt=({HEX})")
    umap = one(kernel, rf"TIROL UEFI MAP ({HEX}) n=([1-9]\d*) desc=(\d+)")
    want = n(s_rsdp[1])
    if n(early[1]) != want or n(rsdp[1]) != want:
        raise CheckError(f"RSDP passed through wrong: stub {s_rsdp[1]}, kernel {early[1]}/{rsdp[1]}")
    if int(rsdp[2]) >= 2 and n(rsdp[4]) == 0:
        raise CheckError("ACPI 2.0+ RSDP without an XSDT")
    if n(block[6]) != 0:
        raise CheckError("kernel reports a DTB on an ACPI-only boot")
    if n(block[3]) != n(s_rsdp[3]):
        raise CheckError(f"system table differs: stub {s_rsdp[3]}, kernel {block[3]}")
    blo, bhi = n(block[1]), n(block[2])
    if blo != n(s_block[1]) or not blo < bhi <= blo + int(s_block[2]) * 4096:
        raise CheckError(f"block differs from the stub's: {s_block[1]} pages {s_block[2]} vs {blo:#x}-{bhi:#x}")
    if not blo + 120 <= n(umap[1]) < bhi or int(umap[3]) < 40:
        raise CheckError("memory map is not inside the block after the header")
    # The v0 boot record, without the UEFI lines.
    record = [line for line in kernel if not line.startswith("TIROL UEFI ")]
    manifest = check.parse_record("\n".join(record) + "\n")
    s = {k: (n(a), n(b)) for k, (a, b) in manifest["spans"].items()}
    for name, (a, b) in s.items():
        if not a < b:
            raise CheckError(f"{name} span is empty or inverted")
    if manifest["ram_mib"] != ram_mib or s["ram"] != (RAM_BASE, RAM_BASE + (ram_mib << 20)):
        raise CheckError("RAM span does not match the requested size")
    if s["console"] != UART or s["input"] != (INPUT_BASE, INPUT_BASE + PAGE):
        raise CheckError("console or input span is not the fixed board window")
    # Free frames must not hand out what firmware still owns (a stale-DTB plan does).
    for what, at in (("RSDP", want), ("system table", n(s_rsdp[3])), ("block", blo)):
        if s["free"][0] <= at < s["free"][1]:
            raise CheckError(f"free range {s['free'][0]:#x}-{s['free'][1]:#x} contains the {what} at {at:#x}")
    if s["dtb"] != (blo, bhi):
        raise CheckError("dtb span is not the boot-info block")
    d, dr = s["dtb"], s["dtb_reserved"]
    if not (dr[0] <= d[0] and d[1] <= dr[1]):
        raise CheckError("block extent is outside its reserved window")
    owned = check.RESERVED + ["free"]
    for name in owned:
        a, b = s[name]
        if a % PAGE or b % PAGE:
            raise CheckError(f"{name} is not 16 KiB aligned")
        if not (s["ram"][0] <= a and b <= s["ram"][1]):
            raise CheckError(f"{name} is outside RAM")
    for i, x in enumerate(owned):
        for y in owned[i + 1:]:
            if s[x][0] < s[y][1] and s[y][0] < s[x][1]:
                raise CheckError(f"{x} overlaps {y}")
    if s["kernel"][1] != s["stack"][0]:
        raise CheckError("kernel and stack spans are not adjacent linker spans")
    image = (s["kernel"][0], s["stack"][1])
    used = [(x["paddr"], x["paddr"] + x["memsz"]) for x in loads if x["memsz"]]
    if not used or (min(a for a, _ in used), max(b for _, b in used)) != image:
        raise CheckError("reported kernel image does not match the ELF load segments")
    if image != (n(s_kernel[1]), n(s_kernel[2])) or n(s_kernel[3]) != image[0]:
        raise CheckError(f"kernel image differs from where the stub loaded it: {s_kernel[0]}")
    if s["free"][1] - s["free"][0] < PAGE:
        raise CheckError("no usable frame range")
    if manifest["input"] != challenge_hex:
        raise CheckError("input bytes differ from what the host loaded (stale or missing)")
    return {"rsdp": f"{want:#x}", "block": f"{blo:#x}", "st": s_rsdp[3],
            "free": [f"{a:#x}" for a in s["free"]], "input": challenge_hex}


def grade_negative(text, terminal):
    """A negative transcript must stop at exactly the named line, before any record."""
    _, kernel = split(text)
    if kernel[:2] != check.PREFIX or kernel[-1] != terminal:
        raise CheckError(f"expected terminal {terminal!r}, got {kernel[-1:]!r}")
    for line in kernel[2:-1]:
        if line.startswith(("TIROL READY", "TIROL LAYOUT", "TIROL SPAN", "TIROL UEFI RSDP")):
            raise CheckError(f"{line!r} present in a negative run: the block was trusted")
    return {"terminal": terminal}


def make_esp(path: Path, stub: Path, kernel: Path):
    env = {"MTOOLS_SKIP_CHECK": "1", "PATH": os.environ.get("PATH", "")}

    def run(*a):
        subprocess.run(list(a), check=True, env=env, capture_output=True)
    with open(path, "wb") as f:
        f.truncate(32 << 20)
    run("mformat", "-i", str(path), "-v", "TIROLESP", "::")
    run("mmd", "-i", str(path), "::/EFI", "::/EFI/BOOT", "::/TIROL")
    run("mcopy", "-i", str(path), str(stub), "::/EFI/BOOT/BOOTAA64.EFI")
    run("mcopy", "-i", str(path), str(kernel), "::/TIROL/KERNEL.ELF")


def boot_uefi(firmware, stub, kernel, ram_mib, input_file, timeout):
    work = Path(tempfile.mkdtemp(prefix="a011-"))
    try:
        esp, code, vars_ = work / "esp.img", work / "code.fd", work / "vars.fd"
        make_esp(esp, stub, kernel)
        shutil.copyfile(firmware, code)
        with open(code, "r+b") as f:  # pflash wants exactly 64 MiB
            f.truncate(64 << 20)
        with open(vars_, "wb") as f:
            f.truncate(64 << 20)
        cmd = [os.environ.get("QEMU", "qemu-system-aarch64"), "-machine", MACHINE,
               "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", f"{ram_mib}M",
               "-drive", f"if=pflash,format=raw,readonly=on,file={code}",
               "-drive", f"if=pflash,format=raw,file={vars_}",
               "-drive", f"if=none,id=esp,format=raw,file={esp}",
               "-device", "virtio-blk-pci,drive=esp",
               "-display", "none", "-monitor", "none", "-serial", "stdio",
               "-nic", "none", "-no-reboot"]
        if input_file:
            cmd += ["-device", f"loader,file={input_file},addr=0x{INPUT_BASE:x},force-raw=on"]
        return check.boot(cmd, timeout=timeout)
    finally:
        shutil.rmtree(work, ignore_errors=True)


def pair(spec):
    name, _, rest = spec.partition("=")
    path, _, terminal = rest.rpartition(":")
    if not (name and path and terminal.startswith("TIROL FAIL UEFI_")):
        raise argparse.ArgumentTypeError(f"want NAME=PATH:TIROL FAIL UEFI_*, got {spec!r}")
    return name, Path(path), terminal


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("layout_elf", type=Path)
    ap.add_argument("--firmware", type=Path, required=True)
    ap.add_argument("--stub", type=Path, required=True)
    ap.add_argument("--tamper", type=pair, action="append", default=[])
    ap.add_argument("--neg-stub", type=pair, action="append", default=[])
    ap.add_argument("--ram", type=int, action="append")
    ap.add_argument("--out", type=Path, default=Path("build/a011-evidence"))
    ap.add_argument("--timeout", type=float, default=240)
    ap.add_argument("--jobs", type=int, default=int(os.environ.get("A011_JOBS", "4")))
    a = ap.parse_args(argv)
    a.out.mkdir(parents=True, exist_ok=True)
    _, loads = check.elf_loads(a.layout_elf.read_bytes())
    tmp = Path(tempfile.mkdtemp(prefix="a011-in-"))

    def positive(ram):
        def go():
            challenge = os.urandom(16)
            path = tmp / f"input-{ram}.bin"
            path.write_bytes(challenge)
            text = boot_uefi(a.firmware, a.stub, a.layout_elf, ram, path, a.timeout)
            (a.out / f"serial-uefi-{ram}.txt").write_text(text)
            return grade_positive(text, challenge.hex(), ram, loads)
        return go

    def negative(name, stub, kernel, terminal):
        def go():
            text = boot_uefi(a.firmware, stub, kernel, 512, None, a.timeout)
            (a.out / f"serial-{name}.txt").write_text(text)
            return grade_negative(text, terminal)
        return go

    cases = [(f"uefi-acpi-{r}", positive(r)) for r in (a.ram or [512, 1024])]
    cases += [(f"tamper-{nm}", negative(f"tamper-{nm}", a.stub, p, t)) for nm, p, t in a.tamper]
    cases += [(f"stub-{nm}", negative(f"stub-{nm}", p, a.layout_elf, t)) for nm, p, t in a.neg_stub]

    def run(case):
        name, fn = case
        try:
            return {"case": name, "result": "pass", **fn()}
        except (CheckError, OSError, UnicodeDecodeError, subprocess.CalledProcessError) as exc:
            return {"case": name, "result": "fail", "error": str(exc)[:800]}
    try:
        with ThreadPoolExecutor(max(1, a.jobs)) as pool:
            results = list(pool.map(run, cases))
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    for r in results:
        print(f"{r['result'].upper():4} {r['case']}" + (f": {r['error']}" if r["result"] == "fail" else ""))
    (a.out / "results-uefi.json").write_text(json.dumps(results, indent=2) + "\n")
    return 0 if results and all(r["result"] == "pass" for r in results) else 1


if __name__ == "__main__":
    sys.exit(main())
