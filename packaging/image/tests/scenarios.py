#!/usr/bin/env python3
"""Z01 scenarios. Usage: scenarios.py --out <dir> [--qemu]

repro: two `tirol build` runs from copies of the sources at different paths, with different
  file order on disk, mtimes and modes, each compiling its kernel from scratch, must give
  bit-identical images.
--qemu: boot cases through `tirol run` (the guest's verdict, read by the strict judge):
  run-hello                 image + Hello.app: SYSTEM ok, BUNDLE ok, T0 UNSUPPORTED app_launch
  neg-modified-framework    one byte of AppKit changed, volume re-sealed: FAIL system file AppKit
  neg-consistent-tamper     AppKit and the manifest changed together: FAIL system Root
  neg-raw-flip              one tree byte flipped, not re-sealed: FAIL system Volume(PayloadDigest)
  neg-bundle-x86            Hello built for x86_64: FAIL bundle exec ... CpuType
  neg-crosvm                --vmm crosvm: UNSUPPORTED, exit 2, no VM started
  control-no-file-check     kernel without the per-file comparison boots the modified
                            framework image to SYSTEM ok: proves the check is what catches it
"""
import argparse
import hashlib
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
IMG = os.path.dirname(HERE)
REPO = os.path.abspath(os.path.join(IMG, "..", ".."))
sys.path.insert(0, os.path.join(IMG, "tools"))
import sysimg  # noqa: E402

APPKIT = "System/Library/Frameworks/AppKit.framework/Versions/A/AppKit"
results = []


def sha(p):
    with open(p, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def record(name, ok, **kw):
    results.append(dict(case=name, ok=ok, **kw))
    print(("PASS " if ok else "FAIL ") + name + " " + json.dumps(kw, sort_keys=True), flush=True)


def copy_sources(dst, scramble):
    """Copy what a build reads: packaging/image, drivers/virtio, the toolchain pin."""
    for rel in ("packaging/image", "drivers/virtio"):
        shutil.copytree(os.path.join(REPO, rel), os.path.join(dst, rel), symlinks=True,
                        ignore=shutil.ignore_patterns("build", "target", "__pycache__", "evidence"))
    shutil.copy(os.path.join(REPO, "rust-toolchain.toml"), dst)
    if scramble:
        for dp, _, fs in os.walk(dst):
            for f in fs:
                p = os.path.join(dp, f)
                os.utime(p, (7, 1_700_000_000))
                m = os.stat(p).st_mode
                os.chmod(p, (m | 0o070) & ~0o007)


def build(src, out, feature=None):
    cmd = [sys.executable, "-I", os.path.join(src, "packaging/image/tirol"), "build", "--out", out]
    if feature:
        cmd += ["--feature", feature]
    p = subprocess.run(cmd, capture_output=True, text=True, cwd=src)
    if p.returncode:
        print(p.stdout, p.stderr)
        raise SystemExit("build failed")
    name = "tirol-0.1.0" + (f"-{feature}" if feature else "")
    with open(os.path.join(out, name + ".json")) as f:
        return os.path.join(out, name + ".img"), json.load(f)


def repro(tmp, out):
    a_src = os.path.join(tmp, "a", "tirol")
    b_src = os.path.join(tmp, "bbbbbbbb", "a-much-deeper", "checkout", "tirol")
    copy_sources(a_src, False)
    copy_sources(b_src, True)
    ia, ra = build(a_src, os.path.join(a_src, "build", "img"))
    ib, rb = build(b_src, os.path.join(tmp, "elsewhere", "img"))
    same = sha(ia) == sha(ib)
    record("repro-bit-identical", same, a=ra["image_sha256"], b=rb["image_sha256"],
           kernel_a=ra["kernel_sha256"], kernel_b=rb["kernel_sha256"], root=ra["manifest_root"])
    shutil.copy(os.path.join(a_src, "build", "img", "tirol-0.1.0.json"), os.path.join(out, "build-a.json"))
    shutil.copy(os.path.join(tmp, "elsewhere", "img", "tirol-0.1.0.json"), os.path.join(out, "build-b.json"))
    return ia, a_src


def run(image, bundle, out, name, extra=()):
    log = os.path.join(out, f"serial-{name}.txt")
    cmd = [sys.executable, "-I", os.path.join(IMG, "tirol"), "run", "--image", image,
           "--log", log, "--json", *extra, bundle]
    p = subprocess.run(cmd, capture_output=True, text=True, timeout=600)
    verdict = json.loads(p.stdout.strip().splitlines()[-1]) if p.returncode in (0, 1, 3) and p.stdout.strip() else {}
    return p.returncode, verdict, p


def write(path, data):
    with open(path, "wb") as f:
        f.write(data)


def qemu(image, a_src, tmp, out):
    hello = os.path.join(IMG, "tests", "Hello.app")
    with open(image, "rb") as f:
        img = f.read()

    code, v, _ = run(image, hello, out, "run-hello")
    record("run-hello", code == 3 and v.get("detail") == "app_launch"
           and any(r.startswith("Z0 SYSTEM ok") for r in v.get("records", [])), exit=code, detail=v.get("detail"))

    bad = os.path.join(tmp, "modified-framework.img")
    write(bad, sysimg.tamper(img, APPKIT, lambda d: d[:10] + bytes([d[10] ^ 1]) + d[11:]))
    code, v, _ = run(bad, hello, out, "neg-modified-framework")
    record("neg-modified-framework", code == 1 and v.get("detail") == f"guest refused: system file {APPKIT}",
           exit=code, detail=v.get("detail"))

    cons = os.path.join(tmp, "consistent-tamper.img")
    write(cons, sysimg.tamper(img, APPKIT, lambda d: d + b"evil\n", update_manifest=True))
    code, v, _ = run(cons, hello, out, "neg-consistent-tamper")
    record("neg-consistent-tamper", code == 1 and v.get("detail") == "guest refused: system Root",
           exit=code, detail=v.get("detail"))

    flip = bytearray(img)
    e = sysimg.twv.read_volume(img)
    off = img.index(e[b"tree"])  # tree bytes are unique enough in the stub image
    flip[off + 3] ^= 0x20
    raw = os.path.join(tmp, "raw-flip.img")
    write(raw, bytes(flip))
    code, v, _ = run(raw, hello, out, "neg-raw-flip")
    record("neg-raw-flip", code == 1 and v.get("detail") == "guest refused: system Volume(PayloadDigest)",
           exit=code, detail=v.get("detail"))

    x86 = os.path.join(tmp, "X86.app")
    shutil.copytree(hello, x86)
    exe = os.path.join(x86, "Contents", "MacOS", "Hello")
    with open(exe, "r+b") as f:
        f.seek(4)
        f.write(struct.pack("<I", 0x01000007))
    code, v, _ = run(image, x86, out, "neg-bundle-x86")
    record("neg-bundle-x86", code == 1 and v.get("detail") == "guest refused: bundle exec Contents/MacOS/Hello CpuType",
           exit=code, detail=v.get("detail"))

    code, _, p = run(image, hello, out, "neg-crosvm", ["--vmm", "crosvm"])
    record("neg-crosvm", code == 2 and "UNSUPPORTED vmm crosvm" in p.stderr, exit=code)
    if os.path.exists(os.path.join(out, "serial-neg-crosvm.txt")):
        record("neg-crosvm-no-vm", False)

    nimg, nrec = build(a_src, os.path.join(tmp, "nfc"), "no-file-check")
    with open(nimg, "rb") as f:
        nbad_bytes = sysimg.tamper(f.read(), APPKIT, lambda d: d[:10] + bytes([d[10] ^ 1]) + d[11:])
    nbad = os.path.join(tmp, "nfc-modified.img")
    write(nbad, nbad_bytes)
    code, v, _ = run(nbad, hello, out, "control-no-file-check")
    record("control-no-file-check", code == 3, exit=code, detail=v.get("detail"),
           note="must NOT catch the modified framework")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--qemu", action="store_true")
    a = ap.parse_args()
    out = os.path.abspath(a.out)
    os.makedirs(out, exist_ok=True)
    tmp = tempfile.mkdtemp(prefix="z01-")
    try:
        image, a_src = repro(tmp, out)
        if a.qemu:
            qemu(image, a_src, tmp, out)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    qv = subprocess.run([os.environ.get("QEMU", "qemu-system-aarch64"), "--version"],
                        capture_output=True, text=True).stdout.split("\n")[0] if a.qemu else None
    with open(os.path.join(out, "results.json"), "w") as f:
        json.dump({"v": 0, "qemu": qv, "cases": results}, f, indent=1, sort_keys=True)
        f.write("\n")
    bad = [r["case"] for r in results if not r["ok"]]
    print("SCENARIOS " + ("FAIL " + " ".join(bad) if bad else "PASS"))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
