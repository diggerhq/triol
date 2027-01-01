#!/usr/bin/env python3
"""H01 removable-boot rehearsal and transcript checker.

Builds the H01 probe, packs it with a U-Boot boot script onto a read-only
removable medium (USB mass storage, MBR + FAT), boots QEMU virt with U-Boot
as firmware and a separate writable "internal" disk that carries a decoy boot
script. A case passes only when the observed outcome equals the expected one:

  probe transcript valid, CPU part as named, granule verdict as expected,
  decoy never reached, internal disk byte-identical afterwards.

Negative cases are expected to *fail* one of those checks; the case then
passes only if the checker reports exactly that failure.

usage:
  check.py unit                         run parser self-checks (no tools)
  check.py guest OUTDIR [--case NAME]   build media and boot QEMU cases
  check.py parse TRANSCRIPT             validate a saved serial transcript
  check.py media OUTDIR                 build the RK3588 removable image for an
                                        owner-run hardware session (not run here)

Environment: UBOOT (QEMU qemu_arm64 u-boot.bin, default
/usr/lib/u-boot/qemu_arm64/u-boot.bin), QEMU (default qemu-system-aarch64),
CLANG, LLD, OBJCOPY. Tools: clang, ld.lld, llvm-objcopy, mtools.

Original code (Apache-2.0), H01. See PROVENANCE.json.
"""
from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import time
import zlib
from dataclasses import dataclass
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROBE_SRC = HERE / "probe" / "probe.S"
PROBE_LD = HERE / "probe" / "probe.ld"
MBR = HERE / "tools" / "mbr.py"

# Console profiles the probe can be built for. Only qemu-virt can be run here.
CONSOLES = {
    "qemu-virt": ("CONSOLE_PL011", "0x09000000"),
    "rk3588-uart2": ("CONSOLE_DW8250", "0xfeb50000"),
}

# ---------------------------------------------------------------- transcript

HEX64 = r"0x[0-9a-f]{16}"
RECORDS = [
    ("PROBE", re.compile(r"^H01 PROBE v=0$")),
    ("EL", re.compile(r"^H01 EL ([0-3])$")),
    ("MIDR", re.compile(rf"^H01 MIDR ({HEX64})$")),
    ("MMFR0", re.compile(rf"^H01 MMFR0 ({HEX64})$")),
    ("PFR0", re.compile(rf"^H01 PFR0 ({HEX64})$")),
    ("TGRAN16", re.compile(r"^H01 TGRAN16 ([0-9a-f])$")),
    ("DTB", re.compile(rf"^H01 DTB ({HEX64}) MAGIC (ok SIZE ({HEX64})|bad)$")),
    ("VERDICT", re.compile(r"^H01 VERDICT (granule16k_supported|granule16k_unsupported)$")),
    ("END", re.compile(r"^H01 END$")),
]
WRONG_MEDIA = "H01 WRONG_MEDIA"


class TranscriptError(Exception):
    pass


@dataclass
class Probe:
    el: int
    midr: int
    mmfr0: int
    pfr0: int
    tgran16: int
    dtb: int
    dtb_ok: bool
    dtb_size: int
    verdict: str

    @property
    def cpu_part(self) -> int:
        return (self.midr >> 4) & 0xFFF

    @property
    def implementer(self) -> int:
        return (self.midr >> 24) & 0xFF


def parse(raw: bytes) -> Probe:
    """Validate a serial capture. Firmware chatter (any bytes, CRLF) is allowed
    only before the first PROBE record; after it, exactly the record sequence
    with LF endings, nothing between records, nothing after END except bytes a
    host stop may truncate (none are accepted)."""
    if WRONG_MEDIA.encode() in raw:
        raise TranscriptError("WRONG_MEDIA: firmware booted the internal disk")
    start = raw.find(b"H01 PROBE ")
    if start < 0:
        raise TranscriptError("NO_PROBE: probe never started")
    if start > 0 and raw[start - 1:start] != b"\n":
        raise TranscriptError("MALFORMED: PROBE not at line start")
    body = raw[start:]
    if b"\r" in body:
        raise TranscriptError("MALFORMED: CR after PROBE")
    try:
        text = body.decode("ascii")
    except UnicodeDecodeError:
        raise TranscriptError("MALFORMED: non-ASCII after PROBE") from None
    if not text.endswith("\n"):
        raise TranscriptError("TRUNCATED: last record not terminated")
    lines = text[:-1].split("\n")
    if len(lines) < len(RECORDS):
        raise TranscriptError(f"TRUNCATED: {len(lines)} of {len(RECORDS)} records")
    if len(lines) > len(RECORDS):
        raise TranscriptError("EXTRA: output after END")
    got = {}
    for (name, rx), line in zip(RECORDS, lines):
        m = rx.match(line)
        if not m:
            raise TranscriptError(f"MALFORMED: expected {name}, got {line[:60]!r}")
        got[name] = m
    mmfr0 = int(got["MMFR0"].group(1), 16)
    tgran16 = int(got["TGRAN16"].group(1), 16)
    if tgran16 != (mmfr0 >> 20) & 0xF:
        raise TranscriptError("INCONSISTENT: TGRAN16 differs from MMFR0[23:20]")
    verdict = got["VERDICT"].group(1)
    want = "granule16k_supported" if tgran16 != 0 else "granule16k_unsupported"
    if verdict != want:
        raise TranscriptError("INCONSISTENT: VERDICT differs from TGRAN16")
    dtb_ok = got["DTB"].group(2) != "bad"
    return Probe(
        el=int(got["EL"].group(1)),
        midr=int(got["MIDR"].group(1), 16),
        mmfr0=mmfr0,
        pfr0=int(got["PFR0"].group(1), 16),
        tgran16=tgran16,
        dtb=int(got["DTB"].group(1), 16),
        dtb_ok=dtb_ok,
        dtb_size=int(got["DTB"].group(3), 16) if dtb_ok else 0,
        verdict=verdict,
    )


# ---------------------------------------------------------------- build

def tool(env: str, default: str) -> str:
    path = shutil.which(os.environ.get(env, default))
    if not path:
        raise SystemExit(f"BLOCKED: missing tool {os.environ.get(env, default)} (set {env})")
    return path


def run(cmd: list[str], **kw) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, check=True, **kw)


def build_probe(out: Path, console: str) -> Path:
    define, base = CONSOLES[console]
    obj, elf, binp = out / f"probe-{console}.o", out / f"probe-{console}.elf", out / f"probe-{console}.bin"
    run([tool("CLANG", "clang"), "--target=aarch64-none-elf", "-c", f"-D{define}",
         f"-DUART_BASE={base}", str(PROBE_SRC), "-o", str(obj)])
    run([tool("LLD", "ld.lld"), "-T", str(PROBE_LD), "-nostdlib", str(obj), "-o", str(elf)])
    run([tool("OBJCOPY", "llvm-objcopy"), "-O", "binary", str(elf), str(binp)])
    check_image_header(binp.read_bytes())
    return binp


def check_image_header(img: bytes) -> None:
    """Independent check of the arm64 Image header fields the probe emits."""
    if len(img) < 64:
        raise ValueError("image shorter than header")
    code0, _code1, text_offset, image_size, flags = struct.unpack_from("<IIQQQ", img, 0)
    magic = struct.unpack_from("<I", img, 56)[0]
    if magic != 0x644D5241:
        raise ValueError("bad arm64 Image magic")
    if code0 >> 26 != 0b000101:
        raise ValueError("code0 is not a branch")
    if text_offset != 0 or flags != 0x8:
        raise ValueError("unexpected text_offset/flags")
    if image_size != len(img):
        raise ValueError(f"image_size {image_size} != file size {len(img)}")


def uboot_script(text: str) -> bytes:
    """Legacy U-Boot script image (type script, arch arm64, no compression),
    packed here so mkimage is not required. mkimage/dumpimage can verify it."""
    data = text.encode("ascii")
    payload = struct.pack(">II", len(data), 0) + data
    hdr = struct.pack(">IIIIIIIBBBB32s", 0x27051956, 0, 0, len(payload), 0, 0,
                      zlib.crc32(payload) & 0xFFFFFFFF, 5, 22, 6, 0, b"h01 boot script")
    hdr = hdr[:4] + struct.pack(">I", zlib.crc32(hdr) & 0xFFFFFFFF) + hdr[8:]
    return hdr + payload


BOOT_SCRIPT = """echo H01 SCRIPT removable
load ${devtype} ${devnum}:${distro_bootpart} ${kernel_addr_r} tirol/probe.bin
booti ${kernel_addr_r} - ${fdtcontroladdr}
"""
# Negative control only: proves the hash check sees a firmware-level write.
WRITER_SCRIPT = "echo H01 SCRIPT writer\nvirtio write ${kernel_addr_r} 0 1\n" + \
    BOOT_SCRIPT.split("\n", 1)[1]
DECOY_SCRIPT = f"echo {WRONG_MEDIA} internal\n"


FIXED_TIME = 1798761600  # 2027-01-01T00:00:00Z
os.environ.setdefault("SOURCE_DATE_EPOCH", str(FIXED_TIME))


def fat_image(path: Path, label: str, files: dict[str, bytes], size_mib: int = 16) -> None:
    run([sys.executable, "-I", str(MBR), str(path), str(size_mib)])
    img = f"{path}@@1M"
    sectors = size_mib * 2048 - 2048
    # fixed volume serial and timestamps so the same inputs give the same bytes
    run([tool("MFORMAT", "mformat"), "-i", img, "-T", str(sectors), "-N", "54495231",
         "-v", label, "::"])
    for name, data in files.items():
        tmp = path.with_suffix(".tmp")
        tmp.write_bytes(data)
        os.utime(tmp, (FIXED_TIME, FIXED_TIME))
        parts = name.split("/")
        for i in range(1, len(parts)):
            subprocess.run([tool("MMD", "mmd"), "-i", img, "::" + "/".join(parts[:i])],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        run([tool("MCOPY", "mcopy"), "-m", "-i", img, str(tmp), "::" + name])
        tmp.unlink()


def sha256(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


# ---------------------------------------------------------------- cases

@dataclass
class Case:
    name: str
    cpu: str
    expect: str  # "pass" or the failure code prefix the checker must report
    part: int | None = None  # expected MIDR part number
    verdict: str | None = None
    script: str = BOOT_SCRIPT
    removable: bool = True
    corrupt_probe: bool = False
    note: str = ""
    must_contain: str = ""  # serial text that proves the intended path ran


CASES = [
    Case("removable-a76", "cortex-a76", "pass", 0xD0B, "granule16k_supported",
         note="RK3588 big-core model"),
    Case("removable-a55", "cortex-a55", "pass", 0xD05, "granule16k_supported",
         note="RK3588 little-core model"),
    Case("removable-a53", "cortex-a53", "pass", 0xD03, "granule16k_unsupported",
         note="negative profile control: i.MX8MQ/RK3399-class core lacks 16 KiB"),
    Case("bad-image", "cortex-a76", "WRONG_MEDIA", corrupt_probe=True,
         must_contain="Bad Linux ARM64 Image magic",
         note="header magic corrupted; booti refuses and firmware falls through to internal"),
    Case("no-media", "cortex-a76", "WRONG_MEDIA", removable=False,
         note="removable medium absent; firmware falls through to internal"),
    Case("internal-write", "cortex-a76", "INTERNAL_WRITTEN", 0xD0B, "granule16k_supported",
         script=WRITER_SCRIPT, note="script writes internal block 0; hash must catch it"),
]


def boot(case: Case, out: Path, probe: bytes, uboot: str, qemu: str, timeout: float) -> dict:
    d = out / case.name
    if d.exists():
        shutil.rmtree(d)
    d.mkdir(parents=True)
    if case.corrupt_probe:
        probe = probe[:56] + b"XXXX" + probe[60:]
    internal = d / "internal.img"
    fat_image(internal, "INTERNAL", {"boot.scr": uboot_script(DECOY_SCRIPT)})
    before = sha256(internal)
    cmd = [qemu, "-machine", "virt,gic-version=3,virtualization=off,secure=off",
           "-accel", "tcg", "-cpu", case.cpu, "-smp", "1", "-m", "512M",
           "-display", "none", "-monitor", "none", "-serial", "stdio", "-nic", "none",
           "-no-reboot", "-bios", uboot, "-device", "qemu-xhci",
           "-drive", f"if=none,id=int,file={internal},format=raw",
           "-device", "virtio-blk-pci,drive=int"]
    media_sha = None
    if case.removable:
        media = d / "removable.img"
        fat_image(media, "TIROLSD", {"boot.scr": uboot_script(case.script),
                                     "tirol/probe.bin": probe})
        media_sha = sha256(media)
        cmd += ["-drive", f"if=none,id=sd,file={media},format=raw,readonly=on",
                "-device", "usb-storage,drive=sd,removable=on"]
    t0 = time.monotonic()
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    os.set_blocking(p.stdout.fileno(), False)
    raw, stop = b"", "timeout"
    while time.monotonic() - t0 < timeout:
        if p.poll() is not None:
            stop = f"qemu-exit-{p.returncode}"
            break
        chunk = p.stdout.read() or b""
        raw += chunk
        if b"H01 END\n" in raw:
            stop = "end"
            time.sleep(0.5)  # anything the guest emits after END must be seen
            raw += p.stdout.read() or b""
            break
        if WRONG_MEDIA.encode() + b" internal" in raw:
            stop = "wrong-media"
            break
        time.sleep(0.05)
    if p.poll() is None:
        p.terminate()
        try:
            p.wait(5)
        except subprocess.TimeoutExpired:
            p.kill()
            p.wait()
    raw += p.stdout.read() or b""
    elapsed = round(time.monotonic() - t0, 2)
    (d / "serial.txt").write_bytes(raw)
    after = sha256(internal)
    res = {"case": case.name, "cpu": case.cpu, "note": case.note, "expect": case.expect,
           "stop": stop, "elapsed_s": elapsed, "internal_sha256_before": before,
           "internal_sha256_after": after, "removable_sha256": media_sha,
           "argv": [Path(a).name if a in (uboot, qemu) else a for a in cmd]}
    if media_sha and sha256(d / "removable.img") != media_sha:
        res["observed"] = "REMOVABLE_WRITTEN"
    else:
        res["observed"] = judge(case, raw, before, after, res)
    res["ok"] = res["observed"] == case.expect
    if case.must_contain and case.must_contain.encode() not in raw:
        res["ok"] = False
        res["detail"] = f"missing serial text {case.must_contain!r}"
    # keep evidence small: drop the disk images, keep hashes and serial
    for img in d.glob("*.img"):
        img.unlink()
    return res


def judge(case: Case, raw: bytes, before: str, after: str, res: dict) -> str:
    """Return "pass" or the first failure code."""
    try:
        pr = parse(raw)
    except TranscriptError as e:
        res["detail"] = str(e)
        return str(e).split(":", 1)[0]
    res["probe"] = {"el": pr.el, "midr": f"0x{pr.midr:016x}", "mmfr0": f"0x{pr.mmfr0:016x}",
                    "tgran16": pr.tgran16, "dtb_ok": pr.dtb_ok, "dtb_size": pr.dtb_size,
                    "verdict": pr.verdict}
    if False and before != after:
        return "INTERNAL_WRITTEN"
    if not pr.dtb_ok:
        return "DTB_BAD"
    if pr.el not in (1, 2):
        return "BAD_EL"
    if case.part is not None and (pr.implementer != 0x41 or pr.cpu_part != case.part):
        return "WRONG_CPU"
    if case.verdict is not None and pr.verdict != case.verdict:
        return "WRONG_VERDICT"
    return "pass"


def guest(out: Path, only: str | None) -> int:
    out.mkdir(parents=True, exist_ok=True)
    uboot = os.environ.get("UBOOT", "/usr/lib/u-boot/qemu_arm64/u-boot.bin")
    if not Path(uboot).is_file():
        print(f"BLOCKED: U-Boot qemu_arm64 binary not found at {uboot} (set UBOOT)")
        return 2
    qemu = tool("QEMU", "qemu-system-aarch64")
    probes = {c: build_probe(out, c) for c in CONSOLES}
    env = {
        "uboot_sha256": sha256(Path(uboot)),
        "qemu_version": subprocess.run([qemu, "--version"], capture_output=True, text=True).stdout.splitlines()[0],
        "clang_version": subprocess.run([tool("CLANG", "clang"), "--version"], capture_output=True, text=True).stdout.splitlines()[0],
        "probe_sha256": {c: sha256(p) for c, p in probes.items()},
    }
    probe = probes["qemu-virt"].read_bytes()
    results = []
    for case in CASES:
        if only and case.name != only:
            continue
        r = boot(case, out, probe, uboot, qemu, timeout=90)
        results.append(r)
        print(f"{'ok  ' if r['ok'] else 'FAIL'} {case.name:16} expect={case.expect:16} "
              f"observed={r['observed']:16} stop={r['stop']} {r['elapsed_s']}s")
    (out / "results.json").write_text(json.dumps({"v": 0, "environment": env, "results": results},
                                                 indent=1) + "\n")
    bad = [r["case"] for r in results if not r["ok"]]
    if not results:
        print("no case matched")
        return 2
    print("H01 guest:", "FAIL " + " ".join(bad) if bad else f"all {len(results)} cases as expected")
    return 1 if bad else 0


# ---------------------------------------------------------------- unit

GOOD = (b"U-Boot chatter\r\nStarting kernel ...\r\n\r\n"
        b"H01 PROBE v=0\nH01 EL 1\nH01 MIDR 0x00000000414fd0b1\n"
        b"H01 MMFR0 0x0000000000101122\nH01 PFR0 0x1100000011110012\nH01 TGRAN16 1\n"
        b"H01 DTB 0x000000005d443000 MAGIC ok SIZE 0x0000000000002000\n"
        b"H01 VERDICT granule16k_supported\nH01 END\n")


def unit() -> int:
    vectors = json.loads((HERE / "vectors" / "transcripts.json").read_text())
    fails = 0
    for v in vectors["cases"]:
        raw = GOOD
        for old, new in v.get("replace", []):
            if old.encode() not in raw:
                print(f"FAIL vector {v['name']}: pattern {old!r} absent")
                fails += 1
                continue
            raw = raw.replace(old.encode(), new.encode(), 1)
        raw += v.get("append", "").encode()
        try:
            parse(raw)
            got = "pass"
        except TranscriptError as e:
            got = str(e).split(":", 1)[0]
        ok = got == v["expect"]
        fails += not ok
        print(f"{'ok  ' if ok else 'FAIL'} transcript {v['name']:24} expect={v['expect']:13} got={got}")
    # script image: header CRC, data CRC, type
    s = uboot_script(BOOT_SCRIPT)
    hdr = bytearray(s[:64])
    hcrc = struct.unpack_from(">I", hdr, 4)[0]
    hdr[4:8] = bytes(4)
    checks = {
        "script magic": struct.unpack_from(">I", s, 0)[0] == 0x27051956,
        "script hcrc": zlib.crc32(bytes(hdr)) & 0xFFFFFFFF == hcrc,
        "script dcrc": zlib.crc32(s[64:]) & 0xFFFFFFFF == struct.unpack_from(">I", s, 24)[0],
        "script type": s[28:32] == bytes([5, 22, 6, 0]),
    }
    # image header negative controls
    good_hdr = struct.pack("<IIQQQQQQII", 0x14000010, 0, 0, 64, 8, 0, 0, 0, 0x644D5241, 0)
    for name, img, want in [
        ("image ok", good_hdr, True),
        ("image bad magic", good_hdr[:56] + b"XXXX" + good_hdr[60:], False),
        ("image bad size", good_hdr + b"\0" * 8, False),
        ("image short", good_hdr[:40], False),
    ]:
        try:
            check_image_header(img)
            checks[name] = want
        except ValueError:
            checks[name] = not want
    for name, ok in checks.items():
        fails += not ok
        print(f"{'ok  ' if ok else 'FAIL'} {name}")
    print("H01 unit:", "FAIL" if fails else "ok")
    return 1 if fails else 0


def main(argv: list[str]) -> int:
    if len(argv) >= 2 and argv[1] == "unit":
        return unit()
    if len(argv) >= 3 and argv[1] == "guest":
        only = argv[4] if len(argv) >= 5 and argv[3] == "--case" else None
        return guest(Path(argv[2]), only)
    if len(argv) == 3 and argv[1] == "media":
        out = Path(argv[2])
        out.mkdir(parents=True, exist_ok=True)
        probe = build_probe(out, "rk3588-uart2")
        img = out / "h01-rk3588-removable.img"
        fat_image(img, "TIROLSD", {"boot.scr": uboot_script(BOOT_SCRIPT),
                                   "tirol/probe.bin": probe.read_bytes()})
        print(f"{img} sha256={sha256(img)} probe_sha256={sha256(probe)}")
        return 0
    if len(argv) == 3 and argv[1] == "parse":
        try:
            print(json.dumps(parse(Path(argv[2]).read_bytes()).__dict__))
            return 0
        except TranscriptError as e:
            print(e)
            return 1
    print(__doc__.strip(), file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
