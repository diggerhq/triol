#!/usr/bin/env python3
"""X01-1 frame readback grader for the Tirol guest display (stdlib only).

Captures the virtio-gpu scanout with QMP `screendump` at checkpoints the guest announces on
serial, compares each capture with an expected frame under a documented tolerance, and
reports the first differing rectangle: its bounding box, the expected element that owns it,
expected and observed colours, and whether the observed pixels are stale from an earlier
checkpoint.

  readback.py run --elf <guest> --spec <spec.json> --out <dir> [--case pci|mmio] [--timeout s]
  readback.py compare <image.ppm|png> --spec <spec.json> --checkpoint <name>
  readback.py compare <image.ppm|png> --expect <reference.ppm|png>

Exit status: 0 every checkpoint passes, 1 a frame or the protocol fails, 2 usage or I/O error.
The report (JSON, v=0) goes to <out>/report.json for `run` and to stdout for `compare`.

Guest side of the checkpoint protocol (serial, ASCII lines, LF):
  RB CHECKPOINT <name>   the frame for <name> is complete on the host; the guest then blocks
                         until it reads one byte from its console (the host's ack)
  RB DONE                no more checkpoints
  RB FAIL ... / RB PANIC ...   guest failure (fails the run)
Other lines are recorded and ignored. See README.md for the spec format and tolerance.
"""
import argparse
import hashlib
import json
import os
import re
import select
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib

QEMU = os.environ.get("QEMU", "qemu-system-aarch64")
MACHINE = os.environ.get("TIROL_MACHINE", "virt-8.2")
V = 0


class Fail(Exception):
    """A graded failure (frame or protocol)."""


class Bad(Exception):
    """Malformed input: spec, image or arguments."""


# ---------------------------------------------------------------- images


class Frame:
    """Packed 8-bit RGB, row-major, top-left origin."""

    def __init__(self, w, h, rgb):
        if w <= 0 or h <= 0 or len(rgb) != w * h * 3:
            raise Bad(f"frame {w}x{h} with {len(rgb)} bytes")
        self.w, self.h, self.rgb = w, h, bytes(rgb)

    def px(self, x, y):
        o = (y * self.w + x) * 3
        return tuple(self.rgb[o:o + 3])


def read_ppm(data):
    m = re.match(rb"P6\s+(\d+)\s+(\d+)\s+(\d+)\s", data)
    if not m:
        raise Bad(f"not a binary PPM: {data[:16]!r}")
    w, h, mx = (int(v) for v in m.groups())
    if mx != 255:
        raise Bad(f"PPM maxval {mx}, want 255")
    px = data[m.end():]
    if len(px) != w * h * 3:
        raise Bad(f"PPM has {len(px)} pixel bytes, want {w}x{h}x3")
    return Frame(w, h, px)


PNG_SIG = b"\x89PNG\r\n\x1a\n"


def read_png(data):
    """8-bit RGB or RGBA, non-interlaced (what QEMU and this tool write). Alpha is dropped."""
    if not data.startswith(PNG_SIG):
        raise Bad("not a PNG")
    pos, idat, hdr = 8, [], None
    while pos + 8 <= len(data):
        n, kind = struct.unpack(">I4s", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + n]
        if len(body) != n:
            raise Bad("truncated PNG chunk")
        if kind == b"IHDR":
            hdr = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            idat.append(body)
        elif kind == b"IEND":
            break
        pos += 12 + n
    if hdr is None:
        raise Bad("PNG without IHDR")
    w, h, depth, ctype, _, _, interlace = hdr
    if depth != 8 or ctype not in (2, 6) or interlace:
        raise Bad(f"unsupported PNG: depth {depth} colour type {ctype} interlace {interlace}")
    bpp = 3 if ctype == 2 else 4
    raw = zlib.decompress(b"".join(idat))
    stride = w * bpp
    if len(raw) != h * (stride + 1):
        raise Bad("PNG data length does not match its size")
    out, prev = bytearray(), bytearray(stride)
    for y in range(h):
        f = raw[y * (stride + 1)]
        line = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            a = line[i - bpp] if i >= bpp else 0
            b = prev[i]
            c = prev[i - bpp] if i >= bpp else 0
            if f == 0:
                continue
            if f == 1:
                p = a
            elif f == 2:
                p = b
            elif f == 3:
                p = (a + b) >> 1
            elif f == 4:
                e = a + b - c
                pa, pb, pc = abs(e - a), abs(e - b), abs(e - c)
                p = a if pa <= pb and pa <= pc else (b if pb <= pc else c)
            else:
                raise Bad(f"PNG filter {f}")
            line[i] = (line[i] + p) & 0xFF
        prev = line
        if bpp == 3:
            out += line
        else:
            for x in range(w):
                out += line[4 * x:4 * x + 3]
    return Frame(w, h, out)


def write_png(frame, path):
    rows = b"".join(b"\x00" + frame.rgb[y * frame.w * 3:(y + 1) * frame.w * 3] for y in range(frame.h))

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
    with open(path, "wb") as f:
        f.write(PNG_SIG + chunk(b"IHDR", struct.pack(">IIBBBBB", frame.w, frame.h, 8, 2, 0, 0, 0))
                + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b""))


def load_image(path):
    with open(path, "rb") as f:
        data = f.read()
    return read_png(data) if data.startswith(PNG_SIG) else read_ppm(data)


# ---------------------------------------------------------------- expected frames


def color(s, where):
    if not isinstance(s, str) or not re.fullmatch(r"#[0-9a-fA-F]{6}", s):
        raise Bad(f"{where}: colour {s!r} is not #rrggbb")
    return bytes.fromhex(s[1:])


def hexcolor(rgb):
    return "#" + bytes(rgb).hex()


def rect_of(d, w, h, where):
    try:
        x, y, rw, rh = (d[k] for k in ("x", "y", "w", "h"))
    except (KeyError, TypeError):
        raise Bad(f"{where}: rectangle needs x, y, w, h") from None
    if not all(isinstance(v, int) and not isinstance(v, bool) for v in (x, y, rw, rh)):
        raise Bad(f"{where}: rectangle fields must be integers")
    # Half-open, non-empty and inside the frame; checked without relying on wraparound.
    if x < 0 or y < 0 or rw <= 0 or rh <= 0 or rw > w - x or rh > h - y:
        raise Bad(f"{where}: rectangle {x},{y} {rw}x{rh} is empty or outside {w}x{h}")
    return (x, y, rw, rh)


class Expected:
    """One checkpoint's expected frame: a background (colour or reference image), named
    rectangles in painter's order, and ignored rectangles."""

    def __init__(self, name, w, h, background, elements, ignore, tol):
        self.name, self.w, self.h = name, w, h
        self.background, self.elements, self.ignore, self.tol = background, elements, ignore, tol
        rgb = bytearray(background.rgb) if isinstance(background, Frame) else bytearray(background * (w * h))
        owner = bytearray(w * h)  # 0 = background, i + 1 = elements[i]
        for i, (_, (x, y, rw, rh), c) in enumerate(elements):
            for yy in range(y, y + rh):
                rgb[(yy * w + x) * 3:(yy * w + x + rw) * 3] = c * rw
                owner[yy * w + x:yy * w + x + rw] = bytes([i + 1]) * rw
        self.frame = Frame(w, h, rgb)
        self.owner = owner
        mask = bytearray(w * h)
        for (x, y, rw, rh) in ignore:
            for yy in range(y, y + rh):
                mask[yy * w + x:yy * w + x + rw] = b"\x01" * rw
        self.ignored = mask

    def element_at(self, x, y):
        i = self.owner[y * self.w + x]
        if i == 0:
            return "background", None
        name, r, _ = self.elements[i - 1]
        return name, r


def load_spec(path):
    with open(path) as f:
        try:
            s = json.load(f)
        except json.JSONDecodeError as e:
            raise Bad(f"{path}: {e}") from None
    if not isinstance(s, dict) or s.get("v") != V:
        raise Bad(f"{path}: want an object with v={V}")
    w, h = s.get("width"), s.get("height")
    if not (isinstance(w, int) and isinstance(h, int) and 0 < w <= 8192 and 0 < h <= 8192):
        raise Bad(f"{path}: width and height must be integers in 1..8192")
    tol = tolerance(s.get("tolerance", {}), path)
    base = os.path.dirname(os.path.abspath(path))
    out, seen = [], set()
    for i, c in enumerate(s.get("checkpoints") or []):
        name = c.get("name")
        where = f"{path}: checkpoint {i}"
        if not isinstance(name, str) or not re.fullmatch(r"[0-9a-z][0-9a-z_.-]{0,63}", name):
            raise Bad(f"{where}: name must match [0-9a-z][0-9a-z_.-]{{0,63}}")
        if name in seen:
            raise Bad(f"{where}: duplicate name {name}")
        seen.add(name)
        if "reference" in c:
            bg = load_image(os.path.join(base, c["reference"]))
            if (bg.w, bg.h) != (w, h):
                raise Bad(f"{where}: reference is {bg.w}x{bg.h}, want {w}x{h}")
        else:
            bg = color(c.get("background"), where)
        els = []
        for j, e in enumerate(c.get("rects", [])):
            ew = f"{where} rect {j}"
            n = e.get("name")
            if not isinstance(n, str) or not n or n == "background":
                raise Bad(f"{ew}: needs a name other than 'background'")
            els.append((n, rect_of(e, w, h, ew), color(e.get("color"), ew)))
        if len(els) > 254:
            raise Bad(f"{where}: at most 254 rectangles")
        ign = [rect_of(r, w, h, f"{where} ignore {j}") for j, r in enumerate(c.get("ignore", []))]
        ctol = tolerance(c["tolerance"], where) if "tolerance" in c else tol
        out.append(Expected(name, w, h, bg, els, ign, ctol))
    if not out:
        raise Bad(f"{path}: no checkpoints")
    return out


def tolerance(t, where):
    ch, px = t.get("channel", 0), t.get("pixels", 0)
    if not (isinstance(ch, int) and 0 <= ch <= 255 and isinstance(px, int) and px >= 0):
        raise Bad(f"{where}: tolerance channel must be 0..255 and pixels >= 0")
    return {"channel": ch, "pixels": px}


# ---------------------------------------------------------------- comparison


def diff_mask(got, want, ignored, ch):
    """1 where some channel differs by more than `ch` and the pixel is not ignored."""
    w, h = got.w, got.h
    mask = bytearray(w * h)
    g, e = got.rgb, want.rgb
    for y in range(h):
        a, b = y * w * 3, (y + 1) * w * 3
        if g[a:b] == e[a:b]:
            continue
        for x in range(w):
            o = a + 3 * x
            if (abs(g[o] - e[o]) > ch or abs(g[o + 1] - e[o + 1]) > ch
                    or abs(g[o + 2] - e[o + 2]) > ch) and not ignored[y * w + x]:
                mask[y * w + x] = 1
    return mask


def component(mask, w, h, start):
    """Bounding box (x, y, w, h) and size of the 8-connected differing region at `start`."""
    seen = bytearray(len(mask))
    stack = [start]
    seen[start] = 1
    x0 = x1 = start % w
    y0 = y1 = start // w
    n = 0
    while stack:
        i = stack.pop()
        n += 1
        x, y = i % w, i // w
        x0, x1, y0, y1 = min(x0, x), max(x1, x), min(y0, y), max(y1, y)
        for dy in (-1, 0, 1):
            yy = y + dy
            if not 0 <= yy < h:
                continue
            for dx in (-1, 0, 1):
                xx = x + dx
                if 0 <= xx < w:
                    j = yy * w + xx
                    if mask[j] and not seen[j]:
                        seen[j] = 1
                        stack.append(j)
    return (x0, y0, x1 - x0 + 1, y1 - y0 + 1), n


def region_matches(got, want, r, ch):
    x, y, rw, rh = r
    for yy in range(y, y + rh):
        a = (yy * got.w + x) * 3
        g, e = got.rgb[a:a + rw * 3], want.rgb[a:a + rw * 3]
        if g != e and (ch == 0 or any(abs(p - q) > ch for p, q in zip(g, e))):
            return False
    return True


def rdict(r):
    return None if r is None else dict(zip(("x", "y", "w", "h"), r))


def compare(got, exp, earlier=()):
    """Grades `got` against `exp`. `earlier` are the expected frames of previous checkpoints,
    most recent last; a differing region that equals one of them is reported as stale."""
    rep = {"v": V, "checkpoint": exp.name, "tolerance": exp.tol,
           "size": {"got": [got.w, got.h], "want": [exp.w, exp.h]}}
    if (got.w, got.h) != (exp.w, exp.h):
        rep.update(verdict="fail", why=f"size {got.w}x{got.h}, want {exp.w}x{exp.h}",
                   mismatched=None, first=None)
        return rep
    mask = diff_mask(got, exp.frame, exp.ignored, exp.tol["channel"])
    bad = sum(mask)
    rep["mismatched"] = bad
    per = {}
    for i, m in enumerate(mask):
        if m:
            n = exp.owner[i]
            k = "background" if n == 0 else exp.elements[n - 1][0]
            per[k] = per.get(k, 0) + 1
    rep["by_element"] = per
    first = None
    if bad:
        start = mask.index(1)
        x, y = start % got.w, start // got.w
        box, n = component(mask, got.w, got.h, start)
        name, er = exp.element_at(x, y)
        first = {"rect": rdict(box), "pixels": n, "first_pixel": [x, y], "element": name,
                 "element_rect": rdict(er), "expected": hexcolor(exp.frame.px(x, y)),
                 "got": hexcolor(got.px(x, y)), "stale_from": None}
        for prev in reversed(earlier):
            if region_matches(got, prev.frame, box, exp.tol["channel"]):
                pname, _ = prev.element_at(x, y)
                first["stale_from"] = {"checkpoint": prev.name, "element": pname}
                break
    rep["first"] = first
    ok = bad <= exp.tol["pixels"]
    rep["verdict"] = "pass" if ok else "fail"
    if not ok:
        rep["why"] = describe(rep)
    return rep


def describe(rep):
    f = rep.get("first")
    if not f:
        return rep.get("why", "")
    r = f["rect"]
    s = (f"{rep['mismatched']} pixels differ; first differing rectangle x={r['x']} y={r['y']} "
         f"w={r['w']} h={r['h']} ({f['pixels']} px) in '{f['element']}': expected {f['expected']} "
         f"got {f['got']}")
    if f["stale_from"]:
        s += f"; stale: matches '{f['stale_from']['element']}' of checkpoint '{f['stale_from']['checkpoint']}'"
    return s


# ---------------------------------------------------------------- QEMU


class Qmp:
    def __init__(self, path, timeout=30):
        deadline = time.monotonic() + timeout
        while True:
            self.s = socket.socket(socket.AF_UNIX)
            try:
                self.s.connect(path)
                break
            except OSError:
                self.s.close()
                if time.monotonic() > deadline:
                    raise Fail("QMP socket never came up") from None
                time.sleep(0.05)
        self.s.settimeout(timeout)
        self.f = self.s.makefile("rwb")
        self._read()
        self.cmd("qmp_capabilities")

    def close(self):
        for c in (self.f, self.s):
            try:
                c.close()
            except OSError:
                pass

    def _read(self):
        while True:
            line = self.f.readline()
            if not line:
                raise Fail("QMP connection closed")
            msg = json.loads(line)
            if "event" not in msg:
                return msg

    def cmd(self, name, **args):
        self.f.write(json.dumps({"execute": name, "arguments": args}).encode() + b"\n")
        self.f.flush()
        r = self._read()
        if "error" in r:
            raise Fail(f"QMP {name}: {r['error']}")
        return r.get("return")


CASES = {
    "mmio": ["-global", "virtio-mmio.force-legacy=false", "-device", "virtio-gpu-device,xres={w},yres={h}"],
    "pci": ["-device", "virtio-gpu-pci,xres={w},yres={h}"],
}


def qemu_argv(case, elf, qmp, w, h, extra=()):
    if case not in CASES:
        raise Bad(f"unknown case {case}; one of {', '.join(CASES)}")
    return ([QEMU, "-machine", f"{MACHINE},gic-version=3,virtualization=off,secure=off,highmem=off",
             "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", "256M", "-nodefaults",
             "-nic", "none", "-no-reboot", "-display", "none", "-serial", "stdio",
             "-monitor", "none", "-qmp", f"unix:{qmp},server=on,wait=off"]
            + [a.format(w=w, h=h) for a in CASES[case]] + list(extra) + ["-kernel", elf])


def run(elf, specs, out, case="pci", timeout=120, extra=(), tag=None):
    """Boots `elf`, grades a screendump at every `RB CHECKPOINT`, and returns the report."""
    tag = tag or case
    os.makedirs(out, exist_ok=True)
    w, h = specs[0].w, specs[0].h
    t0 = time.monotonic()
    rep = {"v": V, "ticket": "X01-1", "case": case, "elf": elf, "checkpoints": []}
    if os.path.exists(elf):
        with open(elf, "rb") as f:
            rep["elf_sha256"] = hashlib.sha256(f.read()).hexdigest()
    lines = []
    with tempfile.TemporaryDirectory(prefix="x011-") as work:
        qmp = os.path.join(work, "qmp.sock")
        argv = qemu_argv(case, elf, qmp, w, h, extra)
        rep["argv"] = argv[1:]
        p = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                             stderr=subprocess.PIPE, start_new_session=True)
        err_buf = []
        err_t = threading.Thread(target=lambda: err_buf.append(p.stderr.read()), daemon=True)
        err_t.start()
        q = None
        buf = b""
        want = list(specs)
        done_specs = []
        try:
            deadline = t0 + timeout
            ended = False
            while not ended:
                left = deadline - time.monotonic()
                if left <= 0:
                    raise Fail(f"timeout after {timeout}s waiting for "
                               + (f"checkpoint '{want[0].name}'" if want else "RB DONE"))
                r, _, _ = select.select([p.stdout], [], [], min(left, 1.0))
                if not r:
                    if p.poll() is not None:
                        raise Fail(f"QEMU exited ({p.returncode}) before RB DONE")
                    continue
                chunk = os.read(p.stdout.fileno(), 4096)
                if not chunk:
                    raise Fail(f"QEMU closed the serial before RB DONE (rc {p.poll()})")
                buf += chunk
                while b"\n" in buf:
                    raw, buf = buf.split(b"\n", 1)
                    line = raw.decode("latin-1").rstrip("\r")
                    lines.append(line)
                    if line.startswith(("RB FAIL", "RB PANIC")):
                        raise Fail(f"guest: {line}")
                    if line == "RB DONE":
                        if want:
                            raise Fail(f"RB DONE before checkpoint '{want[0].name}'")
                        ended = True
                        break
                    m = re.fullmatch(r"RB CHECKPOINT (\S+)", line)
                    if not m:
                        continue
                    name = m.group(1)
                    if not want:
                        raise Fail(f"unexpected extra checkpoint '{name}'")
                    if name != want[0].name:
                        raise Fail(f"checkpoint '{name}', want '{want[0].name}'")
                    exp = want.pop(0)
                    if q is None:
                        q = Qmp(qmp)
                    shot = os.path.join(work, f"{name}.ppm")
                    q.cmd("screendump", filename=shot)
                    got = load_image(shot)
                    png = f"{tag}-{name}.png"
                    write_png(got, os.path.join(out, png))
                    c = compare(got, exp, done_specs)
                    c["capture"] = png
                    rep["checkpoints"].append(c)
                    done_specs.append(exp)
                    print(f"{c['verdict'].upper()} {tag}/{name}" + (f": {c['why']}" if c["verdict"] != "pass" else ""),
                          flush=True)
                    p.stdin.write(b"\n")
                    p.stdin.flush()
            rep["protocol"] = "ok"
        except Fail as e:
            rep["protocol"] = "fail"
            rep["why"] = str(e)
            print(f"FAIL {tag}: {e}", flush=True)
        finally:
            quit_sent = False
            if q is not None:
                try:
                    q.cmd("quit")
                    quit_sent = True
                except (Fail, OSError):
                    pass
            try:
                p.wait(timeout=10 if quit_sent else 0.5)
            except subprocess.TimeoutExpired:
                os.killpg(p.pid, signal.SIGKILL)
                p.wait()
            err_t.join(5)
            for f in (p.stdin, p.stdout, p.stderr):
                try:
                    f.close()
                except OSError:
                    pass
            if q is not None:
                q.close()
    err = b"".join(err_buf).decode("latin-1")
    rep["seconds"] = round(time.monotonic() - t0, 2)
    rep["verdict"] = "pass" if rep["protocol"] == "ok" and all(
        c["verdict"] == "pass" for c in rep["checkpoints"]) else "fail"
    with open(os.path.join(out, f"serial-{tag}.txt"), "w") as f:
        f.write("\n".join(lines) + "\n")
    if err.strip():
        with open(os.path.join(out, f"qemu-stderr-{tag}.txt"), "w") as f:
            f.write(err)
    return rep


# ---------------------------------------------------------------- CLI


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run", help="boot a guest and grade its checkpoints")
    r.add_argument("--elf", required=True)
    r.add_argument("--spec", required=True)
    r.add_argument("--out", required=True)
    r.add_argument("--case", default="pci", choices=sorted(CASES))
    r.add_argument("--tag", help="prefix for output files (default: the case)")
    r.add_argument("--timeout", type=float, default=120)
    r.add_argument("--qemu-arg", action="append", default=[], help="extra QEMU argument (repeatable)")
    c = sub.add_parser("compare", help="grade one image")
    c.add_argument("image")
    g = c.add_mutually_exclusive_group(required=True)
    g.add_argument("--spec")
    g.add_argument("--expect", help="reference image; tolerance from --channel/--pixels")
    c.add_argument("--checkpoint", help="checkpoint name in --spec (default: the first)")
    c.add_argument("--channel", type=int, default=0)
    c.add_argument("--pixels", type=int, default=0)
    a = ap.parse_args(argv)
    try:
        if a.cmd == "run":
            specs = load_spec(a.spec)
            rep = run(a.elf, specs, a.out, a.case, a.timeout, a.qemu_arg, a.tag)
            with open(os.path.join(a.out, f"report-{a.tag or a.case}.json"), "w") as f:
                json.dump(rep, f, indent=1)
                f.write("\n")
        else:
            got = load_image(a.image)
            if a.spec:
                specs = load_spec(a.spec)
                names = [s.name for s in specs]
                if a.checkpoint and a.checkpoint not in names:
                    raise Bad(f"no checkpoint {a.checkpoint}")
                k = names.index(a.checkpoint) if a.checkpoint else 0
                rep = compare(got, specs[k], specs[:k])
            else:
                ref = load_image(a.expect)
                exp = Expected(os.path.basename(a.expect), ref.w, ref.h, ref, [], [],
                               tolerance({"channel": a.channel, "pixels": a.pixels}, "args"))
                rep = compare(got, exp)
            json.dump(rep, sys.stdout, indent=1)
            print()
            if rep["verdict"] != "pass":
                print(f"FAIL {rep['checkpoint']}: {rep['why']}", file=sys.stderr)
    except (Bad, OSError) as e:
        print(f"ERROR {e}", file=sys.stderr)
        return 2
    return 0 if rep["verdict"] == "pass" else 1


if __name__ == "__main__":
    sys.exit(main())
