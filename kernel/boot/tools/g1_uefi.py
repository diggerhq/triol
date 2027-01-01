#!/usr/bin/env python3
"""A01-1 evidence driver: boot a G1 kernel ELF through AZ02's UEFI stub under AAVMF
and judge it with the unchanged T0 runner (qa/runner/t0.py, G1 success sequence).

The challenge is loaded at A01's input page (0x41000000) with QEMU's generic loader,
as under -kernel. Writes <out>/<name>.json (T0 run record) and <name>.serial.txt.

Usage (from the repo root): python3 -I kernel/boot/tools/g1_uefi.py --elf ELF --stub EFI
        --firmware CODE.fd --out DIR --name NAME [--expect g1-success|fail:<line>]
"""
import argparse
import json
from pathlib import Path
import shutil
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from qa.runner import t0  # noqa: E402
import check_uefi  # noqa: E402


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--elf", type=Path, required=True)
    ap.add_argument("--stub", type=Path, required=True)
    ap.add_argument("--firmware", type=Path, required=True)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--name", required=True)
    ap.add_argument("--ram", type=int, default=512)
    ap.add_argument("--expect", default="g1-success")
    a = ap.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="a011-g1-"))
    try:
        esp, code, vars_ = work / "esp.img", work / "code.fd", work / "vars.fd"
        check_uefi.make_esp(esp, a.stub, a.elf)
        shutil.copyfile(a.firmware, code)
        with open(code, "r+b") as f:
            f.truncate(64 << 20)
        with open(vars_, "wb") as f:
            f.truncate(64 << 20)
        template = ["qemu-system-aarch64", "-machine", check_uefi.MACHINE, "-accel", "tcg",
                    "-cpu", "max", "-smp", "1", "-m", f"{a.ram}M",
                    "-drive", f"if=pflash,format=raw,readonly=on,file={code}",
                    "-drive", f"if=pflash,format=raw,file={vars_}",
                    "-drive", f"if=none,id=esp,format=raw,file={esp}",
                    "-device", "virtio-blk-pci,drive=esp",
                    "-device", f"loader,file={t0.PLACEHOLDER},addr=0x41000000,force-raw=on",
                    "-display", "none", "-monitor", "none", "-serial", "stdio",
                    "-nic", "none", "-no-reboot"]
        profile = {"name": "a011-g1-uefi-aavmf", "machine": check_uefi.MACHINE,
                   "ram_mib": a.ram, "firmware": a.firmware.name, "elf": str(a.elf)}
        rec = t0.run(template, a.out / f"{a.name}.json", expected=t0.G1_SUCCESS,
                     profile=profile, timeout=240,
                     limits={"chatter_bytes": 64 * 1024, "serial_bytes": 128 * 1024})
    finally:
        shutil.rmtree(work, ignore_errors=True)
    serial = b"".join(bytes.fromhex(e[2]) for e in rec["events"] if e[0] == "serial")
    (a.out / f"{a.name}.serial.txt").write_bytes(serial)
    v = rec["verdict"]
    print(a.name, json.dumps(v))
    if a.expect == "g1-success":
        return 0 if v.get("class") == t0.PASS else 1
    line = a.expect.removeprefix("fail:")
    text = serial.decode("ascii", "replace").replace("\r", "")
    ok = v.get("class") != t0.PASS and f"\n{line}\n" in text and "T0 BOOT" not in text
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
