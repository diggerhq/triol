#!/usr/bin/env python3
"""EC02 QEMU cases. Usage: check.py <guest-elf> --out <dir>

Each case builds a raw GPT disk with tools/mkdisk.py whose /TIROL/KERNEL.ELF is the guest ELF
under test, boots QEMU virt-8.2 with `-device nvme` on it, and grades the run on the host:
digests are computed here from the build outputs, the image is compared byte for byte
before and after the run, and the guest's serial lines are only cross-checked against them.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
QEMU = os.environ.get("QEMU", "qemu-system-aarch64")
MACHINE = os.environ.get("TIROL_MACHINE", "virt-8.2")
HELLO = os.path.join(HERE, "vectors", "hello.txt")
FORBIDDEN = re.compile(r"virtfs|fsdev|9p|vhost-user|virtiofs|netdev|hostfwd|smb=|vvfat|fat:")
SECTOR = 512


class Fail(Exception):
    pass


def need(cond, msg):
    if not cond:
        raise Fail(msg)


def sha(b):
    return hashlib.sha256(b).hexdigest()


def write_pattern():
    """The guest's write probe: 8 KiB at the scratch partition's first LBA (guest.rs)."""
    return bytes(((((i * 2654435761) & 0xFFFFFFFF) >> 13 | ((i * 2654435761) << 19)) & 0xFF) ^ 0xEC
                 for i in range(8192))


def mkdisk(elf, out, fault):
    meta = out + ".json"
    subprocess.run([sys.executable, "-I", os.path.join(HERE, "tools", "mkdisk.py"), out,
                    "--kernel", elf, "--hello", HELLO, "--fault", fault, "--json", meta],
                   check=True, stdout=subprocess.DEVNULL)
    with open(meta) as f:
        return json.load(f)


def qemu_argv(elf, img):
    a = [QEMU, "-machine", f"{MACHINE},gic-version=3,highmem=off,virtualization=off,secure=off",
         "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", "256M", "-display", "none",
         "-nodefaults", "-nic", "none", "-no-reboot", "-serial", "stdio", "-monitor", "none",
         "-drive", f"if=none,id=d0,format=raw,file={img}",
         "-device", "nvme,serial=tirol-ec02,drive=d0", "-kernel", elf]
    joined = " ".join(a)
    need(not FORBIDDEN.search(joined), f"host mount or network in argv: {joined}")
    return a


def boot(elf, img, log, timeout=240):
    t = time.monotonic()
    p = subprocess.run(qemu_argv(elf, img), stdin=subprocess.DEVNULL, capture_output=True,
                       timeout=timeout)
    dt = time.monotonic() - t
    out = p.stdout.decode("utf-8", "replace")
    with open(log, "w") as f:
        f.write(out)
        if p.stderr:
            f.write("--- stderr\n" + p.stderr.decode("utf-8", "replace"))
    lines = [l.strip() for l in out.splitlines() if l.startswith("EC02 ")]
    need("EC02 OFF" in lines, f"guest did not power off (rc={p.returncode}); see {log}")
    need(not any(l.startswith("EC02 PANIC") for l in lines), f"guest panic; see {log}")
    return lines, dt


def one(lines, prefix):
    m = [l for l in lines if l.startswith(prefix)]
    need(len(m) == 1, f"expected one line starting {prefix!r}, got {m}")
    return m[0]


def kv(line):
    return dict(w.split("=", 1) for w in line.split() if "=" in w)


def common(lines):
    one(lines, "EC02 BOOT")
    pci = one(lines, "EC02 PCI 00:")
    need("1b36:0010 class=010802" in pci, f"not QEMU's NVMe function: {pci}")
    one(lines, "EC02 MSIX ")
    nv = kv(one(lines, "EC02 NVME "))
    need(nv["sn"] == "tirol-ec02" and nv["lba"] == "512", f"identify: {nv}")
    st = kv(one(lines, "EC02 STATS "))
    need(st["interrupts"] == st["commands"] and int(st["commands"]) > 0,
         f"every command must complete through MSI-X: {st}")
    need(st["rejected"] == "0", f"QEMU completions were rejected: {st}")
    return st


def unchanged_except(before, after, lo, hi):
    need(len(before) == len(after), "image size changed")
    need(before[:lo] == after[:lo] and before[hi:] == after[hi:],
         "bytes outside the scratch write probe changed")


def case_good(elf, tmp, out):
    img = os.path.join(tmp, "good.img")
    meta = mkdisk(elf, img, "none")
    before = open(img, "rb").read()
    lines, dt = boot(elf, img, os.path.join(out, "good.log"))
    st = common(lines)
    with open(elf, "rb") as f:
        elf_sha = sha(f.read())
    with open(HELLO, "rb") as f:
        hello = f.read()
    k = kv(one(lines, "EC02 FILE /TIROL/KERNEL.ELF "))
    need(k["sha256"] == elf_sha and int(k["size"]) == os.path.getsize(elf),
         f"KERNEL.ELF digest {k} != build {elf_sha}")
    h = kv(one(lines, "EC02 FILE /TIROL/HELLO.TXT "))
    need(h["sha256"] == sha(hello) and int(h["size"]) == len(hello), f"HELLO.TXT {h}")
    need(one(lines, "EC02 MANIFEST files=") == "EC02 MANIFEST files=2", "manifest count (KERNEL.ELF, HELLO.TXT)")
    v = kv(one(lines, "EC02 VFS /disk/hello.txt "))
    need(v["sha256"] == sha(hello) and int(v["size"]) == len(hello), f"VFS read-back {v}")
    esp = one(lines, "EC02 ESP ")
    need(f"lba={meta['esp'][0]}..{meta['esp'][1]}" in esp, esp)
    w = kv(one(lines, "EC02 WRITE "))
    pat = write_pattern()
    lo = meta["scratch"][0] * SECTOR
    need(int(w["lba"]) == meta["scratch"][0] and w["sha256"] == sha(pat), f"write probe {w}")
    after = open(img, "rb").read()
    need(after[lo:lo + len(pat)] == pat, "scratch bytes on the host image differ from the pattern")
    unchanged_except(before, after, lo, lo + len(pat))
    need(one(lines, "EC02 PROBE driver-range") == "EC02 PROBE driver-range Err(Range) buf=untouched",
         "driver range probe")
    need(one(lines, "EC02 PROBE device-range")
         == "EC02 PROBE device-range Err(Status { sct: 0, sc: 128 }) buf=untouched",
         "device range probe")
    need(one(lines, "EC02 PROBE after") == "EC02 PROBE after Ok(())", "read after status error")
    need(one(lines, "EC02 RESULT") == "EC02 RESULT ok", "guest verdict")
    fsck(after, meta, out)
    return f"kernel sha256={elf_sha[:16]}.. matches build, hello+vfs match, scratch write on " \
           f"host image matches, commands={st['commands']} interrupts={st['interrupts']} " \
           f"{dt:.1f}s"


def fsck(img, meta, out):
    """Independent cross-check of the ESP with dosfstools and mtools, when installed."""
    if not shutil.which("fsck.fat"):
        return
    lo, hi = meta["esp"][0] * SECTOR, (meta["esp"][1] + 1) * SECTOR
    p = os.path.join(out, "esp-after.img")
    with open(p, "wb") as f:
        f.write(img[lo:hi])
    r = subprocess.run(["fsck.fat", "-n", p], capture_output=True, text=True)
    with open(os.path.join(out, "fsck.txt"), "w") as f:
        f.write(r.stdout + r.stderr)
    need(r.returncode == 0, f"fsck.fat -n failed: {r.stdout}{r.stderr}")
    os.unlink(p)


def case_reproducible(elf, tmp, out):
    a, b = os.path.join(tmp, "r1.img"), os.path.join(tmp, "r2.img")
    ma, mb = mkdisk(elf, a, "none"), mkdisk(elf, b, "none")
    need(ma["image_sha256"] == mb["image_sha256"], "two builds of the disk differ")
    return f"image sha256={ma['image_sha256'][:16]}.. twice"


def refused(fault, want):
    def run(elf, tmp, out):
        img = os.path.join(tmp, f"{fault}.img")
        mkdisk(elf, img, fault)
        before = open(img, "rb").read()
        lines, _ = boot(elf, img, os.path.join(out, f"{fault}.log"))
        common(lines)
        need(any(l.startswith(want) for l in lines), f"no {want!r} line")
        need(one(lines, "EC02 RESULT") == "EC02 RESULT fail", "guest must fail")
        need(open(img, "rb").read() == before, "a refused disk was written")
        return one(lines, want)
    return run


def case_short_chain(elf, tmp, out):
    img = os.path.join(tmp, "short.img")
    mkdisk(elf, img, "short-chain")
    lines, _ = boot(elf, img, os.path.join(out, "short-chain.log"))
    common(lines)
    k = one(lines, "EC02 FILE /TIROL/KERNEL.ELF ")
    need(" ERR ShortChain" in k and "sha256=" not in k, f"short file must be an error: {k}")
    need("match" in one(lines, "EC02 FILE /TIROL/HELLO.TXT "), "other files still read")
    need(one(lines, "EC02 RESULT") == "EC02 RESULT fail", "guest must fail")
    return k


def case_corrupt_data(elf, tmp, out):
    img = os.path.join(tmp, "corrupt.img")
    mkdisk(elf, img, "corrupt-data")
    lines, _ = boot(elf, img, os.path.join(out, "corrupt-data.log"))
    common(lines)
    with open(elf, "rb") as f:
        elf_sha = sha(f.read())
    k = one(lines, "EC02 FILE /TIROL/KERNEL.ELF ")
    need(k.endswith(" mismatch") and kv(k)["sha256"] != elf_sha, f"corruption not seen: {k}")
    need(one(lines, "EC02 RESULT") == "EC02 RESULT fail", "guest must fail")
    return k


CASES = {
    "good": case_good,
    "reproducible": case_reproducible,
    "gpt-crc": refused("gpt-crc", "EC02 GPT ERR BadHeaderCrc"),
    "truncate": refused("truncate", "EC02 GPT ERR OutsideDisk"),
    "short-chain": case_short_chain,
    "corrupt-data": case_corrupt_data,
}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("elf")
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    names = os.environ.get("EC02_CASES", ",".join(CASES)).split(",")
    results, failed = {}, 0
    with tempfile.TemporaryDirectory(prefix="ec02-") as tmp:
        for n in names:
            try:
                msg = CASES[n](os.path.abspath(a.elf), tmp, a.out)
                print(f"PASS {n}: {msg}")
                results[n] = {"pass": True, "detail": msg}
            except (Fail, subprocess.SubprocessError, KeyError, ValueError) as e:
                print(f"FAIL {n}: {e}")
                results[n] = {"pass": False, "detail": str(e)}
                failed += 1
    with open(os.path.join(a.out, "results.json"), "w") as f:
        json.dump(results, f, indent=1, sort_keys=True)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
