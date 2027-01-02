#!/usr/bin/env python3
"""EC04 local boot: boot the raw AMI disk under QEMU virt + AAVMF from an NVMe device.

EBS volumes appear to a Graviton guest as NVMe, so the disk goes on QEMU's `nvme` device
(not the virtio-blk superfloppy AZ02 uses) and the firmware has to find the ESP through
the GPT by itself. The transcript is run through the reference T0 runner
(qa/runner/t0.py, expected ["T0 BOOT 14", "T0 END"]) and graded with AZ02's independent
grader (kernel/uefi/check.py grade_positive), read-only.

    boot.py --firmware CODE.fd --image disk.raw --kernel KERNEL.ELF --out DIR [--negative]

--negative boots a disk of the same size with no partition table; it must not reach
T0 BOOT (the pass of the positive case is not vacuous).
Standard library only. Original code.
"""
import argparse
import hashlib
import json
import shutil
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(HERE))
from qa.runner import t0  # noqa: E402
from kernel.uefi import check as az02  # noqa: E402
import mkimage  # noqa: E402


def boot(name, image: Path, firmware: Path, ram_mib, out: Path, qemu, timeout):
    work = Path(tempfile.mkdtemp(prefix=f"ec04-{name}-"))
    try:
        disk, code, vars_ = work / "disk.raw", work / "code.fd", work / "vars.fd"
        shutil.copyfile(image, disk)      # the guest may write; keep the artifact pristine
        shutil.copyfile(firmware, code)
        with open(code, "r+b") as f:      # pflash wants exactly 64 MiB
            f.truncate(64 << 20)
        with open(vars_, "wb") as f:      # empty variable store: no boot entries, removable path
            f.truncate(64 << 20)
        template = [
            qemu, "-machine", az02.MACHINE, "-cpu", "max", "-accel", "tcg", "-m", f"{ram_mib}M",
            "-smp", "1", "-drive", f"if=pflash,format=raw,readonly=on,file={code}",
            "-drive", f"if=pflash,format=raw,file={vars_}",
            "-drive", f"if=none,id=ebs,format=raw,file={disk}",
            "-device", "nvme,drive=ebs,serial=vol-ec04local",
            "-fw_cfg", f"name=opt/tirol/challenge,file={t0.PLACEHOLDER}",
            "-display", "none", "-monitor", "none", "-serial", "stdio", "-nic", "none",
            "-no-reboot",
        ]
        rec = out / f"run-{name}.json"
        if rec.exists():
            rec.unlink()
        profile = {"name": "ec04-qemu-aavmf-nvme", "machine": az02.MACHINE, "ram_mib": ram_mib,
                   "firmware": firmware.name, "disk": "nvme"}
        record = t0.run(template, rec, expected=az02.EXPECTED, profile=profile,
                        timeout=timeout, limits=az02.LIMITS)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    serial = b"".join(bytes.fromhex(e[2]) for e in record["events"] if e[0] == "serial")
    (out / f"serial-{name}.log").write_bytes(serial)
    return record, az02.lines_of(serial)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--firmware", type=Path, required=True)
    ap.add_argument("--image", type=Path, required=True)
    ap.add_argument("--kernel", type=Path, required=True, help="the kernel ELF built into the image")
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--ram", type=int, default=1024)
    ap.add_argument("--qemu", default="qemu-system-aarch64")
    ap.add_argument("--timeout", type=float, default=120.0)
    ap.add_argument("--negative-timeout", type=float, default=45.0)
    a = ap.parse_args(argv)
    a.out.mkdir(parents=True, exist_ok=True)
    img = a.image.read_bytes()
    report = mkimage.check(img)
    kernel = a.kernel.read_bytes()
    if hashlib.sha256(kernel).hexdigest() != report["kernel"]["sha256"]:
        print("FAIL: --kernel is not the kernel inside the image")
        return 1
    span = az02.pt_load_span(kernel)
    results, ok = {}, True

    record, lines = boot("positive", a.image, a.firmware, a.ram, a.out, a.qemu, a.timeout)
    v = record["verdict"]
    try:
        if v["class"] != "pass":
            raise az02.Fail(f"T0 runner: {v['class']} {v['reason']} {v.get('detail', '')}")
        facts = az02.grade_positive(lines, a.ram, span)
        results["positive"] = {"result": "pass", "t0": f"{v['class']} {v['reason']}",
                               "image_sha256": report["sha256"], "elapsed_s": record["elapsed_s"],
                               **facts}
        print(f"PASS positive: image {report['sha256'][:16]} t0={v['class']} {json.dumps(facts)}")
    except az02.Fail as e:
        ok = False
        results["positive"] = {"result": "fail", "t0": f"{v['class']} {v['reason']}", "why": str(e)}
        print(f"FAIL positive: {e}")

    blank = a.out / "blank.raw.tmp"
    with open(blank, "wb") as f:
        f.truncate(len(img))
    try:
        record, lines = boot("negative-no-gpt", blank, a.firmware, a.ram, a.out, a.qemu,
                             a.negative_timeout)
    finally:
        blank.unlink()
    v = record["verdict"]
    if v["class"] == "pass" or "T0 BOOT 14" in lines:
        ok = False
        results["negative-no-gpt"] = {"result": "fail", "why": "blank disk reached T0 BOOT"}
        print("FAIL negative-no-gpt: blank disk reached T0 BOOT")
    else:
        results["negative-no-gpt"] = {"result": "pass", "t0": f"{v['class']} {v['reason']}"}
        print(f"PASS negative-no-gpt: t0={v['class']}/{v['reason']} (no boot, as expected)")
    (a.out / "summary.json").write_text(json.dumps(results, indent=1, sort_keys=True) + "\n")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
