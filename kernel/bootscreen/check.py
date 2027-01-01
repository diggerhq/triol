#!/usr/bin/env python3
"""V01 boot-screen checks: boot the harness under QEMU with a ramfb display,
take a QMP screendump, and read the screen back.

Stdlib only. The checker keeps its own geometry and palette, reads glyph
shapes from vectors/font.txt, and decodes text off the screen block by block:
every font cell must be a uniform SCALE x SCALE block of exactly the ink or
the background colour. The decoded console must equal the serial transcript
line for line, and the wordmark must decode to TIROL with the mountain probes
and a golden hash of the logo band matching. Each boot gets a fresh random
16-byte challenge at A01's input page (0x41000000), which the guest must echo
in the T0 block that ends the transcript (E07 rung 1). See README.md.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import selectors
import socket
import struct
import subprocess
import sys
import tempfile
import time
import zlib

HERE = Path(__file__).resolve().parent
W, H = 800, 600
BG, SUN, PEAK_BACK, PEAK_FRONT, SNOW, PANEL, TEXT = (
    0x0E1A2B, 0xE8A33D, 0x24534A, 0x2F6B5E, 0xF2F5F7, 0x08111C, 0x9FE3C1)
MARK = dict(x=255, y=270, scale=10, text="TIROL", ink=SNOW, bg=BG)
LOGO_BAND = (0, 370)  # rows [0, 370): sky, sun, peaks, wordmark and bar
PANEL_RECT = (24, 380, 752, 204)
GRID = dict(x=40, y=386, scale=2, cols=60, rows=11)
# (x, y, colour) spot checks, independent of the font decoder.
PROBES = [
    (0, 0, BG), (W - 1, H - 1, BG), (W - 1, 0, BG), (0, H - 1, BG),
    (470, 75, SNOW),            # back peak apex
    (470, 150, PEAK_BACK),      # back peak flank
    (330, 240, PEAK_FRONT),     # left front peak
    (565, 200, PEAK_FRONT),     # right front peak
    (630, 85, SUN),             # sun, upper right
    (400, 250, PEAK_FRONT),     # ridge line
    (256, 353, SUN),            # amber bar under the wordmark
    (30, 580, PANEL), (770, 386, PANEL),
]
TERMINAL = re.compile(r"^(T0 END|TIROL (PANIC|FAIL [A-Z_]+))\r?\n", re.M)
INPUT_ADDR = 0x41000000  # A01 INPUT_BASE
LIMIT = 8192


class CheckError(Exception):
    pass


def load_font(path=HERE / "vectors" / "font.txt"):
    """Map 7-tuple of 5-bit rows -> character (' ' for space, None for box)."""
    lines = [l for l in path.read_text().splitlines() if l and not l.startswith(";")]
    font = {}
    i = 0
    while i < len(lines):
        name = lines[i].removeprefix("glyph ")
        rows = tuple(int(r.replace("#", "1").replace(".", "0"), 2) for r in lines[i + 1:i + 8])
        if len(rows) != 7 or rows in font:
            raise CheckError(f"bad or duplicate glyph {name!r} in font vector")
        font[rows] = {"space": " ", "box": None}.get(name, name)
        i += 8
    return font


FONT = load_font()


class Image:
    def __init__(self, width, height, rgb):
        if len(rgb) != width * height * 3:
            raise CheckError("pixel data length does not match the image size")
        self.width, self.height, self.rgb = width, height, rgb

    def px(self, x, y):
        o = (y * self.width + x) * 3
        r, g, b = self.rgb[o:o + 3]
        return (r << 16) | (g << 8) | b

    def rows(self, y0, y1):
        return self.rgb[y0 * self.width * 3:y1 * self.width * 3]


def parse_ppm(data):
    m = re.match(rb"P6\s+(\d+)\s+(\d+)\s+255\s", data)
    if not m:
        raise CheckError("screendump is not a binary 8-bit PPM")
    return Image(int(m[1]), int(m[2]), data[m.end():])


def png_bytes(img):
    """Encode RGB as PNG (filter 0 on every row, zlib level 9)."""
    raw = b"".join(b"\x00" + img.rows(y, y + 1) for y in range(img.height))

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", img.width, img.height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def parse_png(data):
    """Decode the PNGs this script writes (8-bit RGB, filter 0). Used by the tests."""
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise CheckError("not a PNG")
    pos, idat, size = 8, b"", None
    while pos < len(data):
        n, kind = struct.unpack_from(">I4s", data, pos)
        body = data[pos + 8:pos + 8 + n]
        if kind == b"IHDR":
            size = struct.unpack(">IIBBBBB", body)
            if size[2:] != (8, 2, 0, 0, 0):
                raise CheckError("unsupported PNG format")
        elif kind == b"IDAT":
            idat += body
        pos += 12 + n
    w, h = size[:2]
    raw = zlib.decompress(idat)
    stride = w * 3 + 1
    if len(raw) != stride * h or any(raw[y * stride] for y in range(h)):
        raise CheckError("unsupported PNG filter or size")
    return Image(w, h, b"".join(raw[y * stride + 1:(y + 1) * stride] for y in range(h)))


def read_cell(img, x, y, scale, ink, bg):
    """Decode one 5x7 glyph at (x, y). Returns the character, or raises."""
    rows = []
    for gy in range(7):
        bits = 0
        for gx in range(5):
            x0, y0 = x + gx * scale, y + gy * scale
            c = img.px(x0, y0)
            if c not in (ink, bg):
                raise CheckError(f"pixel ({x0},{y0}) is 0x{c:06x}, not ink or background")
            for dy in range(scale):
                for dx in range(scale):
                    if img.px(x0 + dx, y0 + dy) != c:
                        raise CheckError(f"font block at ({x0},{y0}) is not uniform")
            bits = (bits << 1) | (c == ink)
        rows.append(bits)
    # The gap column and gap rows of the cell must be background.
    for dy in range(7 * scale):
        for dx in range(scale):
            if img.px(x + 5 * scale + dx, y + dy) != bg:
                raise CheckError(f"glyph gap at ({x + 5 * scale + dx},{y + dy}) is not background")
    ch = FONT.get(tuple(rows))
    if ch is None:
        raise CheckError(f"unknown glyph at ({x},{y}): {rows}")
    return ch


def read_text(img, x, y, scale, count, ink, bg):
    return "".join(read_cell(img, x + i * 6 * scale, y, scale, ink, bg) for i in range(count))


def logo_hash(img):
    return hashlib.sha256(img.rows(*LOGO_BAND)).hexdigest()


def read_console(img):
    g = GRID
    lines = []
    for r in range(g["rows"]):
        y = g["y"] + r * 9 * g["scale"]
        lines.append(read_text(img, g["x"], y, g["scale"], g["cols"], TEXT, PANEL).rstrip(" "))
        # The two spacer rows under each text row must be plain panel.
        for dy in range(7 * g["scale"], 9 * g["scale"]):
            for dx in range(g["cols"] * 6 * g["scale"]):
                if img.px(g["x"] + dx, y + dy) != PANEL:
                    raise CheckError(f"ink between console rows at ({g['x'] + dx},{y + dy})")
    while lines and not lines[-1]:
        lines.pop()
    return lines


def analyze(img, serial_lines, expect_hash=None):
    """All screen checks. Returns a dict of findings; raises CheckError on the first failure."""
    if (img.width, img.height) != (W, H):
        raise CheckError(f"SIZE: display is {img.width}x{img.height}, expected {W}x{H}")
    for x, y, c in PROBES:
        got = img.px(x, y)
        if got != c:
            raise CheckError(f"PROBE: ({x},{y}) is 0x{got:06x}, expected 0x{c:06x}")
    try:
        mark = read_text(img, MARK["x"], MARK["y"], MARK["scale"], len(MARK["text"]), MARK["ink"], MARK["bg"])
    except CheckError as e:
        raise CheckError(f"LOGO: {e}") from None
    if mark != MARK["text"]:
        raise CheckError(f"LOGO: wordmark reads {mark!r}")
    h = logo_hash(img)
    if expect_hash is not None and h != expect_hash:
        raise CheckError(f"LOGO_HASH: logo band sha256 {h} differs from the golden {expect_hash}")
    x, y, w, hh = PANEL_RECT
    for yy in (y, y + hh - 1):
        for xx in range(x, x + w):
            if img.px(xx, yy) != PANEL:
                raise CheckError(f"PANEL: edge pixel ({xx},{yy}) is not panel colour")
    try:
        lines = read_console(img)
    except CheckError as e:
        raise CheckError(f"CONSOLE: {e}") from None
    # The 5x7 font has no lower case: the guest draws hex a-f as A-F.
    if lines != [line.upper() for line in serial_lines]:
        raise CheckError(f"CONSOLE: screen {lines} differs from serial {serial_lines}")
    return {"wordmark": mark, "logo_sha256": h, "console": lines}


def expected_serial(ram, challenge):
    return ["TIROL BOOT", "TIROL EL 1", f"TIROL RAM_MIB {ram}", "TIROL GRANULE_KIB 16",
            f"TIROL DISPLAY RAMFB {W}X{H}", "TIROL READY",
            "T0 BOOT 14", "T0 START 1", f"T0 DATA 1 1 {challenge}", "T0 EXIT 1 0", "T0 END"]


def qemu_command(elf, ram, qmp, challenge_file):
    return [os.environ.get("QEMU", "qemu-system-aarch64"),
            "-machine", os.environ.get("TIROL_MACHINE", "virt-8.2") + ",gic-version=3,virtualization=off,secure=off",
            "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", f"{ram}M",
            "-display", "none", "-monitor", "none", "-serial", "stdio",
            "-qmp", f"unix:{qmp},server=on,wait=off",
            "-device", "ramfb", "-nic", "none", "-no-reboot", "-kernel", str(elf),
            "-device", f"loader,file={challenge_file},addr={INPUT_ADDR:#x},force-raw=on"]


class Qmp:
    def __init__(self, path, deadline):
        while True:
            try:
                self.s = socket.socket(socket.AF_UNIX)
                self.s.settimeout(max(0.1, deadline - time.monotonic()))
                self.s.connect(str(path))
                break
            except OSError:
                self.s.close()
                if time.monotonic() > deadline:
                    raise CheckError("QMP socket never came up")
                time.sleep(0.05)
        self.buf = b""
        self.recv()  # greeting
        self.cmd("qmp_capabilities")

    def recv(self):
        while b"\n" not in self.buf:
            chunk = self.s.recv(65536)
            if not chunk:
                raise CheckError("QMP closed")
            self.buf += chunk
        line, self.buf = self.buf.split(b"\n", 1)
        return json.loads(line)

    def cmd(self, name, **args):
        self.s.sendall(json.dumps({"execute": name, "arguments": args}).encode() + b"\n")
        while True:
            msg = self.recv()
            if "return" in msg:
                return msg["return"]
            if "error" in msg:
                raise CheckError(f"QMP {name}: {msg['error'].get('desc')}")


def boot_and_dump(elf, ram, workdir, challenge, timeout=30):
    """Boot with `challenge` at the input page until a terminal serial record, then
    screendump. Returns (serial, ppm bytes or error)."""
    qmp_path = Path(workdir) / "qmp.sock"
    ppm_path = Path(workdir) / "screen.ppm"
    challenge_path = Path(workdir) / "challenge.bin"
    for p in (qmp_path, ppm_path):
        p.unlink(missing_ok=True)
    challenge_path.write_bytes(challenge)
    deadline = time.monotonic() + timeout
    serial, err = bytearray(), bytearray()
    with subprocess.Popen(qemu_command(elf, ram, qmp_path, challenge_path), stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0) as proc:
        try:
            with selectors.DefaultSelector() as sel:
                sel.register(proc.stdout, selectors.EVENT_READ, serial)
                sel.register(proc.stderr, selectors.EVENT_READ, err)
                while not TERMINAL.search(serial.decode("ascii", "replace")):
                    left = deadline - time.monotonic()
                    if left <= 0:
                        raise CheckError(f"timeout | serial {bytes(serial)!r} | stderr {bytes(err)!r}")
                    if not sel.get_map():
                        raise CheckError(f"QEMU exited | serial {bytes(serial)!r} | stderr {bytes(err)!r}")
                    for key, _ in sel.select(left):
                        chunk = os.read(key.fd, 4096)
                        if not chunk:
                            sel.unregister(key.fileobj)
                        key.data.extend(chunk)
                        if len(key.data) > LIMIT:
                            raise CheckError("output limit exceeded")
            qmp = Qmp(qmp_path, deadline)
            try:
                qmp.cmd("screendump", filename=str(ppm_path))
                dump = ppm_path.read_bytes()
            except CheckError as e:
                dump = e
            try:
                qmp.cmd("quit")
            except (CheckError, OSError):
                pass
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
    return serial.decode("ascii"), dump


def serial_lines(text):
    return [l.removesuffix("\r") for l in text.split("\n") if l]


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("clean")
    ap.add_argument("skip_display")
    ap.add_argument("wrong_stride")
    ap.add_argument("skip_input")
    ap.add_argument("--out", required=True)
    ap.add_argument("--golden", default=str(HERE / "vectors" / "expect.json"))
    ap.add_argument("--update-golden", action="store_true",
                    help="write the clean-512 logo hash as the new golden (review the PNG first)")
    a = ap.parse_args()
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    golden = json.loads(Path(a.golden).read_text())
    cases = [("clean-512", a.clean, 512, True), ("clean-256", a.clean, 256, True),
             ("negative-skip-display", a.skip_display, 512, False),
             ("negative-wrong-stride", a.wrong_stride, 512, False),
             ("negative-skip-input", a.skip_input, 512, False)]
    results, ok = [], True
    with tempfile.TemporaryDirectory(prefix="v01-") as tmp:
        for name, elf, ram, positive in cases:
            # Fresh per boot; never all zeros, so the skip-input echo cannot match it.
            challenge = os.urandom(16)
            while not any(challenge):
                challenge = os.urandom(16)
            serial, dump = boot_and_dump(elf, ram, tmp, challenge)
            (out / f"serial-{name}.txt").write_text(serial)
            lines = serial_lines(serial)
            want = expected_serial(ram, challenge.hex())
            r = {"case": name, "ram_mib": ram, "challenge": challenge.hex(), "serial": lines}
            try:
                if lines != want:
                    raise CheckError(f"SERIAL: {lines} != {want}")
                if isinstance(dump, Exception):
                    raise CheckError(f"SCREENDUMP: {dump}")
                img = parse_ppm(dump)
                png = png_bytes(img)
                (out / f"screen-{name}.png").write_bytes(png)
                r["png_bytes"] = len(png)
                r.update(analyze(img, lines, None if a.update_golden else golden["logo_sha256"]))
                r["verdict"] = "pass"
                if a.update_golden and name == "clean-512":
                    golden["logo_sha256"] = r["logo_sha256"]
                    Path(a.golden).write_text(json.dumps(golden, indent=1) + "\n")
            except CheckError as e:
                r["verdict"], r["reason"] = "fail", str(e)
            expected = "pass" if positive else "fail"
            r["expected"] = expected
            good = r["verdict"] == expected
            # A display negative must fail on the screen, not on serial: its transcript
            # is healthy. The input negative must fail on the echoed challenge.
            fails_on = "SERIAL" if name == "negative-skip-input" else None
            if not positive and r.get("reason", "").startswith("SERIAL") != (fails_on == "SERIAL"):
                good = False
            if positive and r.get("png_bytes", 0) >= 200 * 1024:
                good, r["reason"] = False, "PNG is not under 200 KiB"
            ok &= good
            results.append(r)
            print(f"{'ok ' if good else 'BAD'} {name}: {r['verdict']}" + (f" ({r['reason']})" if "reason" in r else ""))
    (out / "results.json").write_text(json.dumps(results, indent=1) + "\n")
    if not ok:
        print("CHECK FAIL: V01 screen cases")
        sys.exit(1)
    print("V01 screen cases pass")


if __name__ == "__main__":
    main()
