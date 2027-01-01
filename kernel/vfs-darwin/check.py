#!/usr/bin/env python3
"""K05 QEMU run. Usage: check.py <guest-elf> --out <dir>

Stages the scenario scripts in vectors/ as one TWV1 input volume (F09's tools/twv.py), boots
the guest under QEMU with that raw image as its only device, and grades every serial line on
the host:

  ops      vs vectors/tirol.out   (pinned Tirol output; the Mac capture is vectors/darwin.out)
  case-ci  vs vectors/case-ci.expect
  case-cs  vs vectors/case-cs.expect
  unsup    vs vectors/unsup.expect, plus its `T0 UNSUPPORTED` lines

Prints one `PASS|FAIL|PENDING <name> <detail>` line per check; exits 1 if any check failed.
"""
import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
VEC = os.path.join(HERE, "vectors")
sys.path.insert(0, os.path.join(HERE, "..", "..", "drivers", "virtio", "tools"))
import twv  # noqa: E402

QEMU = os.environ.get("QEMU", "qemu-system-aarch64")
MACHINE = os.environ.get("TIROL_MACHINE", "virt-8.2")
FORBIDDEN = re.compile(r"virtfs|fsdev|9p|vhost-user|virtiofs|netdev|-net\b|hostfwd|smb=|vvfat|fat:")
UNSUP = re.compile(r"^T0 UNSUPPORTED 1 [0-9a-z_]{1,32}$")
SCENARIOS = [("ops", "tirol.out"), ("case-ci", "case-ci.expect"),
             ("case-cs", "case-cs.expect"), ("unsup", "unsup.expect")]


def sha(b):
    return hashlib.sha256(b).hexdigest()


def read(name):
    with open(os.path.join(VEC, name), "rb") as f:
        return f.read()


def qemu_argv(elf, img):
    # The temporary filename is data, not a device option. Keep it a single
    # local file value in QEMU's comma-separated drive specification.
    img = os.path.abspath(img)
    if "," in img:
        raise SystemExit("comma in QEMU image path")
    drive = "if=none,id=d0,format=raw,file={},readonly=on"
    a = [QEMU, "-machine", f"{MACHINE},gic-version=3,virtualization=off,secure=off",
         "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", "256M", "-display", "none",
         "-nodefaults", "-nic", "none", "-no-reboot", "-serial", "stdio", "-monitor", "none",
         "-global", "virtio-mmio.force-legacy=false",
         "-drive", drive,
         "-device", "virtio-blk-device,drive=d0", "-kernel", elf]
    joined = " ".join(a).replace("-nic none", "")
    if FORBIDDEN.search(joined):
        raise SystemExit(f"host mount or network in argv: {joined}")
    a[a.index("-drive") + 1] = drive.format(img)
    return a


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("elf")
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    results, inputs = [], {}

    def verdict(state, name, detail=""):
        results.append({"check": name, "state": state, "detail": detail})
        print(f"{state} {name} {detail}".rstrip())

    with tempfile.TemporaryDirectory() as t:
        src = os.path.join(t, "v")
        os.mkdir(src)
        for name, _ in SCENARIOS:
            data = read(f"{name}.txt")
            inputs[f"{name}.txt"] = sha(data)
            with open(os.path.join(src, f"{name}.txt"), "wb") as f:
                f.write(data)
        img = os.path.join(t, "input.img")
        with open(img, "wb") as f:
            f.write(twv.stage("input", src))
        with open(img, "rb") as f:
            inputs["input.img"] = sha(f.read())
        argv = qemu_argv(a.elf, img)
        p = subprocess.run(argv, stdin=subprocess.DEVNULL, capture_output=True, timeout=300)
    serial = p.stdout.decode("latin-1")
    with open(os.path.join(a.out, "serial.txt"), "w") as f:
        f.write(serial)
    lines = [l.rstrip("\r") for l in serial.splitlines()]
    k5 = [l for l in lines if l.startswith("K5 ")]
    ok_boot = p.returncode == 0 and k5[:1] == ["K5 BOOT"] and k5[-1:] == ["K5 OFF"]
    bad = [l for l in k5 if l.startswith(("K5 PANIC", "K5 ERR"))]
    verdict("PASS" if ok_boot and not bad else "FAIL", "boot",
            f"rc={p.returncode} " + (bad[0] if bad else "clean power-off"))

    stack = [l for l in k5 if l.startswith("K5 STACK untouched=")]
    left = int(stack[0].split("=")[1]) if stack else 0
    verdict("PASS" if left > 0 else "FAIL", "stack", f"untouched={left}")

    out = {}
    for l in k5:
        m = re.match(r"^K5 OUT ([a-z-]+) (.*)$", l)
        if m:
            out.setdefault(m.group(1), []).append(m.group(2))
    for name, exp in SCENARIOS:
        got = "".join(x + "\n" for x in out.get(name, []))
        want = read(exp).decode()
        if got == want:
            verdict("PASS", name, f"{len(out.get(name, []))} lines = {exp}")
        else:
            gl, wl = got.splitlines(), want.splitlines()
            i = next((i for i in range(max(len(gl), len(wl)))
                      if i >= len(gl) or i >= len(wl) or gl[i] != wl[i]), 0)
            verdict("FAIL", name, f"first difference: got {gl[i] if i < len(gl) else '<end>'!r}"
                    f" want {wl[i] if i < len(wl) else '<end>'!r}")

    unsup = [l for l in lines if l.startswith("T0 ")]
    shapes_ok = all(UNSUP.match(l) for l in unsup)
    names = sorted(l.split()[-1] for l in unsup)
    verdict("PASS" if shapes_ok and names == ["clonefile_dir"] else "FAIL", "t0-unsupported",
            ",".join(names) or "<none>")

    mac = os.path.join(VEC, "darwin.out")
    if os.path.exists(mac):
        got = "".join(x + "\n" for x in out.get("ops", []))
        same = got == open(mac).read()
        verdict("PASS" if same else "FAIL", "mac", "ops output vs vectors/darwin.out")
    else:
        verdict("PENDING", "mac", "vectors/darwin.out not captured yet (tools/attrprobe.c)")

    with open(os.path.join(a.out, "results.json"), "w") as f:
        json.dump({"inputs": inputs, "argv": argv[1:], "results": results}, f, indent=1)
    return 1 if any(r["state"] == "FAIL" for r in results) else 0


if __name__ == "__main__":
    sys.exit(main())
