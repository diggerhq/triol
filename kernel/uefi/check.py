#!/usr/bin/env python3
"""AZ02 guest checks: boot the UEFI stub from a FAT ESP under QEMU virt + AAVMF.

Each case builds a fresh FAT ESP (mtools) holding \\EFI\\BOOT\\BOOTAA64.EFI (the stub) and
\\TIROL\\KERNEL.ELF (the probe), boots it through the reference T0 runner
(qa/runner/t0.py `run`, expected ["T0 BOOT 14", "T0 END"]) and then grades the transcript
here, independently of the stub and the probe:

- the RSDP and system table the stub saw before ExitBootServices equal what the kernel got;
- the memory map the kernel printed is page aligned and non-overlapping, its digest and
  count match the MAP line, and its RAM adds up to the -m size;
- the kernel ELF's PT_LOAD pages (read here from the file) are loader_code in that map;
- negative controls end in `T0 PANIC uefi_<reason>` with the expected reason.

Usage: check.py --firmware CODE.fd --probe ELF --stub EFI [--neg NAME=EFI ...] --out DIR
Standard library only. Original code.
"""
import argparse
import json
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

EXPECTED = ["T0 BOOT 14", "T0 END"]
MACHINE = "virt-8.2,gic-version=3,virtualization=off,secure=off"
RAM_BASE = 0x4000_0000
PAGE = 4096
# Pre-BOOT output now carries firmware chatter, the stub's lines and the map.
LIMITS = {"chatter_bytes": 64 * 1024, "serial_bytes": 128 * 1024}
NEGATIVE = {
    "skip-ebs": "uefi_boot_services_live",
    "stale-key": "uefi_boot_services_live",
    "stale-map": "uefi_stale_map",
}
NON_RAM = {"mmio", "mmio_port", "reserved"}
TYPES = ["reserved", "loader_code", "loader_data", "boot_code", "boot_data", "rt_code", "rt_data",
         "conventional", "unusable", "acpi_reclaim", "acpi_nvs", "mmio", "mmio_port", "pal_code",
         "persistent", "unaccepted"]
ANSI = re.compile(rb"\x1b\[[0-9;=?]*[A-Za-z]")
HEX = r"0x[0-9a-f]+"


class Fail(Exception):
    pass


def lines_of(serial: bytes):
    text = ANSI.sub(b"", serial).replace(b"\r", b"").decode("ascii", "replace")
    return [line.strip() for line in text.split("\n") if line.strip()]


def pt_load_span(elf: bytes):
    """Page span of the PT_LOAD segments, read from the ELF64 program headers."""
    if elf[:4] != b"\x7fELF" or elf[4] != 2:
        raise Fail("probe is not ELF64")
    phoff, = struct.unpack_from("<Q", elf, 32)
    phentsize, phnum = struct.unpack_from("<HH", elf, 54)
    lo, hi = None, None
    for i in range(phnum):
        ptype, _, _, _, paddr, _, memsz = struct.unpack_from("<IIQQQQQ", elf, phoff + i * phentsize)
        if ptype == 1 and memsz:
            s, e = paddr & ~(PAGE - 1), (paddr + memsz + PAGE - 1) & ~(PAGE - 1)
            lo = s if lo is None else min(lo, s)
            hi = e if hi is None else max(hi, e)
    if lo is None:
        raise Fail("probe has no PT_LOAD")
    return lo, hi


def fnv1a(h, data):
    for b in data:
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def covered(mem, start, end, kinds):
    at = start
    while at < end:
        hit = [m for m in mem if m[0] in kinds and m[1] <= at < m[2]]
        if not hit:
            return False
        at = hit[0][2]
    return True


def grade_positive(lines, ram_mib, kernel_span):
    """Independent grading of a passing transcript. Returns a summary dict or raises Fail."""
    def one(pattern):
        got = [m for m in (re.fullmatch(pattern, line) for line in lines) if m]
        if len(got) != 1:
            raise Fail(f"want exactly one line matching {pattern!r}, got {len(got)}")
        return got[0]

    stub = one(rf"TIROL UEFI STUB RSDP ({HEX}) DTB ({HEX}) ST ({HEX})")
    block = one(rf"TIROL UEFI STUB BLOCK ({HEX}) pages (\d+)")
    info = one(rf"TIROL UEFI INFO v=0 block=({HEX}) st=({HEX}) st_rev=({HEX}) key=({HEX}) "
               rf"ebs_attempts=(\d+) stub_el=1 kernel=({HEX})-({HEX}) entry=({HEX}) dtb=({HEX})")
    rsdp = one(rf"TIROL UEFI RSDP ({HEX}) rev=(\d+) oem=(\S+) rsdt=({HEX}) xsdt=({HEX})")
    mp = one(rf"TIROL UEFI MAP n=(\d+) desc=(\d+) ram_kib=(\d+) conventional_kib=(\d+) "
             rf"loader_kib=(\d+) digest=(0x[0-9a-f]{{16}})")
    ebs = one(rf"TIROL UEFI EBS boot_services=0x0 cntv_ctl=({HEX}) cntp_ctl=({HEX})")
    n = lambda s: int(s, 16)  # noqa: E731

    if n(stub[1]) != n(rsdp[1]) or n(stub[1]) == 0:
        raise Fail(f"RSDP passed through wrong: stub saw {stub[1]}, kernel got {rsdp[1]}")
    if n(stub[3]) != n(info[2]):
        raise Fail(f"system table passed through wrong: {stub[3]} vs {info[2]}")
    if n(stub[2]) != n(info[9]):
        raise Fail("DTB pointer passed through wrong")
    if n(block[1]) != n(info[1]):
        raise Fail(f"block address differs: stub {block[1]}, kernel {info[1]}")
    if int(rsdp[2]) < 2 or n(rsdp[5]) == 0:
        raise Fail("want an ACPI 2.0+ RSDP with an XSDT")
    if int(info[5]) < 1:
        raise Fail("ExitBootServices attempts < 1")
    for ctl in (ebs[1], ebs[2]):
        if n(ctl) & 0b011 == 0b001:  # ENABLE set, IMASK clear
            raise Fail("a firmware timer is still armed after ExitBootServices")

    mem = []
    for line in lines:
        m = re.fullmatch(rf"TIROL UEFI MEM (\w+) ({HEX}) ({HEX}) ({HEX})", line)
        if m:
            if m[1] not in TYPES:
                raise Fail(f"unknown memory type {m[1]}")
            mem.append((m[1], n(m[2]), n(m[3])))
    if len(mem) != int(mp[1]) or not mem:
        raise Fail(f"MAP n={mp[1]} but {len(mem)} MEM lines")
    digest = 0xCBF29CE484222325
    for kind, s, e in mem:
        if s % PAGE or e % PAGE or e <= s:
            raise Fail(f"bad descriptor {kind} {s:#x}-{e:#x}")
        for v in (TYPES.index(kind), s, (e - s) // PAGE):
            digest = fnv1a(digest, struct.pack("<Q", v))
    if f"0x{digest:016x}" != mp[6]:
        raise Fail(f"map digest {mp[6]} does not match the MEM lines (0x{digest:016x})")
    spans = sorted((s, e) for _, s, e in mem)
    for (s0, e0), (s1, _) in zip(spans, spans[1:]):
        if s1 < e0:
            raise Fail(f"descriptors overlap at {s1:#x}")
    ram = [(s, e) for k, s, e in mem if k not in NON_RAM]
    ram_bytes = sum(e - s for s, e in ram)
    if ram_bytes != ram_mib << 20 or int(mp[3]) * 1024 != ram_bytes:
        raise Fail(f"map describes {ram_bytes >> 10} KiB of RAM, want {ram_mib << 10}")
    if not covered(mem, RAM_BASE, RAM_BASE + (ram_mib << 20), set(TYPES) - NON_RAM):
        raise Fail("RAM has a hole in the map")
    k0, k1 = kernel_span
    if (n(info[6]), n(info[7])) != (k0, k1) or not covered(mem, k0, k1, {"loader_code"}):
        raise Fail(f"kernel PT_LOAD {k0:#x}-{k1:#x} is not the loader_code the map describes")
    b0 = n(block[1])
    if not covered(mem, b0, b0 + int(block[2]) * PAGE, {"loader_data"}):
        raise Fail("boot-info block is not loader_data in the map")
    if not covered(mem, n(rsdp[1]), n(rsdp[1]) + 36, {"acpi_reclaim", "acpi_nvs", "rt_data"}):
        raise Fail("RSDP is not in ACPI or runtime memory")
    return {"rsdp": rsdp[1], "xsdt": rsdp[5], "oem": rsdp[3], "system_table": info[2],
            "map_key": info[4], "ebs_attempts": int(info[5]), "descriptors": len(mem),
            "ram_kib": ram_bytes >> 10, "conventional_kib": int(mp[4]), "digest": mp[6]}


def grade_negative(lines, want):
    panics = [line for line in lines if line.startswith("T0 PANIC ")]
    if not panics:
        raise Fail("negative control did not panic")
    got = panics[0].split(" ", 2)[2]
    if got != want:
        raise Fail(f"negative control panicked with {got}, want {want}")
    if "T0 BOOT 14" in lines:
        raise Fail("negative control reached T0 BOOT")
    return {"panic": got}


def make_esp(path: Path, stub: Path, probe: Path):
    subprocess.run(["truncate", "-s", "32M", str(path)], check=True)
    env = {"MTOOLS_SKIP_CHECK": "1", "PATH": shutil.os.environ.get("PATH", "")}
    run = lambda *a: subprocess.run(list(a), check=True, env=env, capture_output=True)  # noqa: E731
    run("mformat", "-i", str(path), "-v", "TIROLESP", "::")  # FAT16 superfloppy
    run("mmd", "-i", str(path), "::/EFI", "::/EFI/BOOT", "::/TIROL")
    run("mcopy", "-i", str(path), str(stub), "::/EFI/BOOT/BOOTAA64.EFI")
    run("mcopy", "-i", str(path), str(probe), "::/TIROL/KERNEL.ELF")


def boot(name, stub, probe, firmware, ram_mib, out: Path, qemu, timeout):
    work = Path(tempfile.mkdtemp(prefix=f"az02-{name}-"))
    try:
        esp, code, vars_ = work / "esp.img", work / "code.fd", work / "vars.fd"
        make_esp(esp, stub, probe)
        shutil.copyfile(firmware, code)
        with open(code, "r+b") as f:  # pflash wants exactly 64 MiB
            f.truncate(64 << 20)
        with open(vars_, "wb") as f:
            f.truncate(64 << 20)
        template = [
            qemu, "-machine", MACHINE, "-cpu", "max", "-accel", "tcg", "-m", f"{ram_mib}M",
            "-smp", "1", "-drive", f"if=pflash,format=raw,readonly=on,file={code}",
            "-drive", f"if=pflash,format=raw,file={vars_}",
            "-drive", f"if=none,id=esp,format=raw,file={esp}",
            "-device", "virtio-blk-pci,drive=esp",
            # The runner's fresh challenge, reachable through fw_cfg; unused by v0.
            "-fw_cfg", f"name=opt/tirol/challenge,file={t0.PLACEHOLDER}",
            "-display", "none", "-monitor", "none", "-serial", "stdio", "-nic", "none",
            "-no-reboot",
        ]
        rec_path = out / f"run-{name}.json"
        if rec_path.exists():
            rec_path.unlink()
        profile = {"name": "az02-qemu-aavmf", "machine": MACHINE, "ram_mib": ram_mib,
                   "firmware": firmware.name}
        record = t0.run(template, rec_path, expected=EXPECTED, profile=profile,
                        timeout=timeout, limits=LIMITS)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    serial = b"".join(bytes.fromhex(e[2]) for e in record["events"] if e[0] == "serial")
    (out / f"serial-{name}.log").write_bytes(serial)
    return record, lines_of(serial)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--firmware", type=Path, required=True)
    ap.add_argument("--probe", type=Path, required=True)
    ap.add_argument("--stub", type=Path, required=True)
    ap.add_argument("--neg", action="append", default=[], help="NAME=stub.efi")
    ap.add_argument("--ram", type=int, action="append", help="MiB, repeatable (default 512, 1024)")
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--qemu", default="qemu-system-aarch64")
    ap.add_argument("--timeout", type=float, default=120.0)
    a = ap.parse_args(argv)
    a.out.mkdir(parents=True, exist_ok=True)
    kernel_span = pt_load_span(a.probe.read_bytes())
    cases = [(f"positive-{r}", a.stub, r, None) for r in (a.ram or [512, 1024])]
    for spec in a.neg:
        name, path = spec.split("=", 1)
        cases.append((f"negative-{name}", Path(path), 512, NEGATIVE[name]))
    results, ok = {}, True
    for name, stub, ram, want in cases:
        record, lines = boot(name, stub, a.probe, a.firmware, ram, a.out, a.qemu, a.timeout)
        v = record["verdict"]
        try:
            if want is None:
                if v["class"] != "pass":
                    raise Fail(f"T0 runner: {v['class']} {v['reason']} {v.get('detail', '')}")
                facts = grade_positive(lines, ram, kernel_span)
            else:
                if v["class"] == "pass":
                    raise Fail("T0 runner passed a negative control")
                facts = grade_negative(lines, want)
            results[name] = {"result": "pass", "t0": f"{v['class']} {v['reason']}",
                             "elapsed_s": record["elapsed_s"], **facts}
            print(f"PASS {name}: t0={v['class']}/{v['reason']} {json.dumps(facts)}")
        except Fail as e:
            ok = False
            results[name] = {"result": "fail", "t0": f"{v['class']} {v['reason']}", "why": str(e)}
            print(f"FAIL {name}: {e}")
    (a.out / "summary.json").write_text(json.dumps(results, indent=1, sort_keys=True) + "\n")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
