#!/usr/bin/env python3
"""A01 boot checks: run the layout-record guest under QEMU and validate its v0 boot record.

Stdlib only. Independent of the kernel code: it re-derives the ELF load segments
from the file, checks every span relation itself and compares the input bytes
with the ones it loaded. See README.md for the cases and exact commands.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import selectors
import struct
import subprocess
import sys
import tempfile
import time

RAM_BASE = 0x4000_0000
INPUT_BASE = 0x4100_0000
PAGE = 1 << 14
UART = (0x0900_0000, 0x0900_1000)
SPAN_ORDER = ["ram", "dtb", "dtb_reserved", "kernel", "stack", "input", "console", "free"]
RESERVED = ["dtb_reserved", "kernel", "stack", "input"]
PREFIX = ["TIROL BOOT", "TIROL EL 1"]
LIMIT = 8192


class CheckError(Exception):
    pass


def elf_loads(data):
    """Return PT_LOAD entries of a little-endian ELF64 AArch64 file."""
    if data[:4] != b"\x7fELF" or data[4] != 2 or data[5] != 1:
        raise CheckError("not a little-endian ELF64 file")
    machine, = struct.unpack_from("<H", data, 18)
    if machine != 183:
        raise CheckError(f"ELF machine {machine} is not AArch64")
    entry, phoff = struct.unpack_from("<QQ", data, 24)
    phentsize, phnum = struct.unpack_from("<HH", data, 54)
    if phentsize != 56 or phoff + phnum * 56 > len(data):
        raise CheckError("bad program header table")
    loads = []
    for i in range(phnum):
        kind, flags, off, vaddr, paddr, filesz, memsz, align = struct.unpack_from(
            "<IIQQQQQQ", data, phoff + i * 56)
        if kind == 1:
            loads.append({"flags": flags, "offset": off, "vaddr": vaddr, "paddr": paddr,
                          "filesz": filesz, "memsz": memsz, "align": align})
    return entry, loads


def parse_record(text):
    """Parse a complete layout-record transcript into a v0 manifest dict."""
    lines = text.split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    lines = [line.removesuffix("\r") for line in lines]
    if lines[:2] != PREFIX or len(lines) != 16:
        raise CheckError(f"expected 16 records, got {len(lines)}: {lines[:3]}")
    ram = re.fullmatch(r"TIROL RAM_MIB ([1-9][0-9]*)", lines[2])
    if not ram or lines[3] != "TIROL GRANULE_KIB 16" or lines[15] != "TIROL READY":
        raise CheckError("boot prefix or terminal record differs")
    info = re.fullmatch(r"TIROL INFO v=0 el=(1) page_shift=(14) midr=0x([0-9a-f]{16}) "
                        r"mmfr0=0x([0-9a-f]{16}) pfr0=0x([0-9a-f]{16})", lines[4])
    if not info:
        raise CheckError(f"bad INFO record {lines[4]!r}")
    spans = {}
    for name, line in zip(SPAN_ORDER, lines[5:13]):
        m = re.fullmatch(rf"TIROL SPAN {name} 0x([0-9a-f]{{16}}) 0x([0-9a-f]{{16}})", line)
        if not m:
            raise CheckError(f"bad SPAN record {line!r}, expected {name}")
        spans[name] = [int(m[1], 16), int(m[2], 16)]
    inp = re.fullmatch(r"TIROL INPUT ([0-9a-f]{32})", lines[13])
    if not inp or lines[14] != "TIROL LAYOUT v=0 spans=8":
        raise CheckError("bad INPUT or LAYOUT record")
    return {
        "v": 0, "ram_mib": int(ram[1]), "el": 1, "page_shift": 14,
        "cpu": {"midr": "0x" + info[3], "mmfr0": "0x" + info[4], "pfr0": "0x" + info[5]},
        "spans": {k: [f"0x{a:x}", f"0x{b:x}"] for k, (a, b) in spans.items()},
        "input": inp[1],
    }


def validate(manifest, expected_input, ram_mib, loads):
    """Independent checks of a parsed manifest. Raises CheckError on the first failure."""
    s = {k: (int(a, 16), int(b, 16)) for k, (a, b) in manifest["spans"].items()}
    for name, (a, b) in s.items():
        if not a < b:
            raise CheckError(f"{name} span is empty or inverted")
    if manifest["ram_mib"] != ram_mib or s["ram"] != (RAM_BASE, RAM_BASE + (ram_mib << 20)):
        raise CheckError("RAM span does not match the requested size")
    if s["console"] != UART:
        raise CheckError("console is not the board-contract PL011 window")
    if s["input"] != (INPUT_BASE, INPUT_BASE + PAGE):
        raise CheckError("input page is not the fixed 16 KiB page")
    ram = s["ram"]
    reserved = RESERVED + ["free"]
    for name in reserved:
        a, b = s[name]
        if a % PAGE or b % PAGE:
            raise CheckError(f"{name} is not 16 KiB aligned")
        if not (ram[0] <= a and b <= ram[1]):
            raise CheckError(f"{name} is outside RAM")
    for i, x in enumerate(reserved):
        for y in reserved[i + 1:]:
            if s[x][0] < s[y][1] and s[y][0] < s[x][1]:
                raise CheckError(f"{x} overlaps {y}")
    if s["console"][0] < ram[1] and ram[0] < s["console"][1]:
        raise CheckError("console overlaps RAM")
    d, dr = s["dtb"], s["dtb_reserved"]
    if not (dr[0] <= d[0] and d[1] <= dr[1]):
        raise CheckError("DTB extent is outside its reserved window")
    if s["free"][1] != ram[1] or s["free"][1] - s["free"][0] < PAGE:
        raise CheckError("no usable frame range up to the end of RAM")
    if s["kernel"][1] != s["stack"][0]:
        raise CheckError("kernel and stack spans are not adjacent linker spans")
    image = (s["kernel"][0], s["stack"][1])
    for seg in loads:
        if seg["memsz"] == 0:
            continue
        lo, hi = seg["vaddr"], seg["vaddr"] + seg["memsz"]
        if seg["paddr"] != seg["vaddr"]:
            raise CheckError("PT_LOAD paddr differs from vaddr")
        if not (image[0] <= lo and hi <= image[1]):
            raise CheckError(f"PT_LOAD 0x{lo:x}-0x{hi:x} outside the reported kernel image")
    used = [(x["vaddr"], x["vaddr"] + x["memsz"]) for x in loads if x["memsz"]]
    if not used or min(a for a, _ in used) != image[0] or max(b for _, b in used) != image[1]:
        raise CheckError("reported kernel image does not match the ELF load segments")
    if manifest["input"] != expected_input:
        raise CheckError("input bytes differ from what the host loaded (stale or missing)")


def qemu_command(elf, ram, cpu="max", input_file=None):
    cmd = [os.environ.get("QEMU", "qemu-system-aarch64"),
           "-machine", os.environ.get("TIROL_MACHINE", "virt-8.2") + ",gic-version=3,virtualization=off,secure=off",
           "-accel", "tcg", "-cpu", cpu, "-smp", "1", "-m", f"{ram}M",
           "-display", "none", "-monitor", "none", "-serial", "stdio",
           "-nic", "none", "-no-reboot", "-kernel", str(elf)]
    if input_file:
        cmd += ["-device", f"loader,file={input_file},addr=0x{INPUT_BASE:x},force-raw=on"]
    return cmd


# Only a complete line counts: a chunk can end in the middle of a record.
TERMINAL = re.compile(r"^TIROL (READY|PANIC|FAIL [A-Z_]+)\r?\n", re.M)


def boot(cmd, timeout=20):
    """Return serial text up to and including the first terminal record, bounded."""
    deadline = time.monotonic() + timeout
    serial, err = bytearray(), bytearray()
    with subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, bufsize=0) as proc:
        try:
            with selectors.DefaultSelector() as sel:
                sel.register(proc.stdout, selectors.EVENT_READ, serial)
                sel.register(proc.stderr, selectors.EVENT_READ, err)
                while True:
                    left = deadline - time.monotonic()
                    if left <= 0:
                        raise CheckError(f"timeout | serial {bytes(serial)!r} | stderr {bytes(err)!r}")
                    if not sel.get_map():
                        raise CheckError(f"QEMU exited | serial {bytes(serial)!r} | stderr {bytes(err)!r}")
                    for key, _ in sel.select(left):
                        chunk = os.read(key.fd, 4096)
                        if not chunk:
                            sel.unregister(key.fileobj)
                            continue
                        key.data.extend(chunk)
                        if len(key.data) > LIMIT:
                            raise CheckError("output limit exceeded")
                    text = serial.decode("ascii")
                    m = TERMINAL.search(text)
                    if m:
                        time.sleep(0.3)  # catch anything the guest prints after a terminal record
                        while sel.select(0):
                            for key, _ in sel.select(0):
                                chunk = os.read(key.fd, 4096)
                                if not chunk:
                                    sel.unregister(key.fileobj)
                                key.data.extend(chunk)
                            if not sel.get_map():
                                break
                        text = serial.decode("ascii")
                        if text[m.end():]:
                            raise CheckError(f"bytes after terminal record: {text[m.end():]!r}")
                        return text
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()


def expect_terminal(text, terminal, forbidden=("TIROL READY", "TIROL LAYOUT")):
    lines = text.rstrip("\n").split("\n")
    if lines[:2] != PREFIX or lines[-1] != terminal:
        raise CheckError(f"expected terminal {terminal!r}, got {lines[-1:]!r}")
    for bad in forbidden:
        if any(line.startswith(bad) for line in lines[:-1]):
            raise CheckError(f"{bad} present in a negative run")


def run_cases(layout_elf, panic_elf, out):
    out.mkdir(parents=True, exist_ok=True)
    _, loads = elf_loads(Path(layout_elf).read_bytes())
    results = []

    def case(name, fn):
        try:
            detail = fn()
            results.append({"case": name, "result": "pass", **(detail or {})})
        except CheckError as exc:
            results.append({"case": name, "result": "fail", "error": str(exc)[:600]})
        print(f"{results[-1]['result'].upper():4} {name}", flush=True)

    with tempfile.TemporaryDirectory() as tmp:
        def layout(ram):
            def go():
                challenge = os.urandom(16)
                path = Path(tmp) / f"input-{ram}.bin"
                path.write_bytes(challenge)
                text = boot(qemu_command(layout_elf, ram, input_file=path))
                (out / f"serial-layout-{ram}.txt").write_text(text)
                manifest = parse_record(text)
                validate(manifest, challenge.hex(), ram, loads)
                (out / f"manifest-{ram}.json").write_text(json.dumps(manifest, indent=2) + "\n")
                return {"input": challenge.hex()}
            return go

        def stale():
            # Negative control: boot without loading input, then validate against
            # fresh bytes. The checker must reject the (zero) page as stale.
            text = boot(qemu_command(layout_elf, 512))
            (out / "serial-no-input.txt").write_text(text)
            manifest = parse_record(text)
            try:
                validate(manifest, os.urandom(16).hex(), 512, loads)
            except CheckError as exc:
                return {"rejected": str(exc), "observed_input": manifest["input"]}
            raise CheckError("stale input page was accepted")

        def negative(name, cmd, terminal):
            def go():
                text = boot(cmd)
                (out / f"serial-{name}.txt").write_text(text)
                expect_terminal(text, terminal)
                return {"terminal": terminal}
            return go

        case("layout-256", layout(256))
        case("layout-512", layout(512))
        case("stale-input-rejected", stale)
        case("forced-panic", negative("panic", qemu_command(panic_elf, 512), "TIROL PANIC"))
        case("granule-cortex-a53", negative("granule", qemu_command(layout_elf, 512, cpu="cortex-a53"),
                                             "TIROL FAIL GRANULE"))
        case("ram-16-no-input-page", negative("ram16", qemu_command(layout_elf, 16), "TIROL FAIL OUTSIDE_RAM"))
    (out / "results.json").write_text(json.dumps(results, indent=2) + "\n")
    return all(r["result"] == "pass" for r in results)


def environment(elfs):
    def sh(*cmd):
        try:
            return subprocess.run(cmd, capture_output=True, text=True, timeout=20).stdout.strip()
        except OSError as exc:
            return f"unavailable: {exc}"
    qemu = os.environ.get("QEMU", "qemu-system-aarch64")
    machines = sh(qemu, "-machine", "help")
    return {
        "rustc": sh("rustc", "-Vv"),
        "cargo": sh("cargo", "-V"),
        "python": sys.version.split()[0],
        "qemu": sh(qemu, "--version"),
        "qemu_package": sh("dpkg-query", "-W", "-f=${Package} ${Version} ${Architecture}\n",
                           "qemu-system-arm", "qemu-system-data"),
        "os": sh("sh", "-c", ". /etc/os-release; echo $PRETTY_NAME"),
        "host_arch": os.uname().machine,
        "board": os.environ.get("TIROL_MACHINE", "virt-8.2"),
        "board_listed": any(line.split()[:1] == ["virt-8.2"] for line in machines.splitlines()),
        "cpu": "max (TCG), negative control cortex-a53",
        "elf_sha256": {str(p): hashlib.sha256(Path(p).read_bytes()).hexdigest() for p in elfs},
    }


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("layout_elf", type=Path, help="tirol-boot built with --features layout-record")
    ap.add_argument("panic_elf", type=Path, help="tirol-boot built with --features force-panic,layout-record")
    ap.add_argument("--out", type=Path, default=Path("build/a01-evidence"))
    args = ap.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    env = environment([args.layout_elf, args.panic_elf])
    (args.out / "environment.json").write_text(json.dumps(env, indent=2) + "\n")
    ok = run_cases(args.layout_elf, args.panic_elf, args.out)
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
