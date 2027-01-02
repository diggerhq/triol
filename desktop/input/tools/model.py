#!/usr/bin/env python3
"""X04 reference model: the NSEvent stream a vector must produce. Original (Apache-2.0).

An independent Python statement of the translation rules in README.md (written apart from the
Rust translator and sharing only the data: keytable.py and the layouts xkbgen.py compiles from
xkeyboard-config). Dead-key composition uses Unicode NFC here, not the Rust table. The T0
runner grades the guest's records against this model's lines.

This model is what the X04 translator claims a Mac does. It is not a Mac capture: grading
against the reference profile's captures (vectors/mac-reference/) is pending a Mac.

  model.py VECTOR [--expect OUT.json] [--lines]
"""
import argparse
import json
import sys
import unicodedata
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import keytable  # noqa: E402
import xkbgen  # noqa: E402
from drive import parse  # noqa: E402  (same vector parser QEMU is driven with)

W, H = 1280, 800
ABS_MAX = 0x7FFF  # QEMU's virtio tablet and multitouch report 0..32767
THRESHOLD = 800
DEAD_FLAG = 0x8000_0000
SHIFT, CONTROL, OPTION, COMMAND, CAPS = 0x20000, 0x40000, 0x80000, 0x100000, 0x10000
ACCENTS = {  # spacing accent (xkbgen.DEAD) -> combining mark
    0x60: 0x300, 0xB4: 0x301, 0x5E: 0x302, 0x7E: 0x303, 0xA8: 0x308, 0xB8: 0x327,
    0xAF: 0x304, 0x2DA: 0x30A, 0x2C7: 0x30C, 0x2D8: 0x306, 0x2DD: 0x30B, 0x2DB: 0x328,
    0x2D9: 0x307, 0x323: 0x323, 0x309: 0x309, 0x31B: 0x31B,
}


def chars(cs):
    return ".".join(f"{c:x}" for c in cs) if cs else "-"


class Model:
    def __init__(self, layout):
        spec = next(x for x in xkbgen.build()["layouts"] if x["id"] == layout)
        self.levels = {k["evdev"]: k["levels"] for k in spec["keys"]}
        self.physical = spec["physical"]
        self.keys = {row[0]: row for row in keytable.KEYS}
        self.device = set()  # evdev codes of held modifiers
        self.caps = False
        self.dead = None
        self.x, self.y = W * 50, H * 50  # centipoints, top-left origin
        self.buttons = set()
        self.fingers = {}  # slot -> [id, x, y]
        self.state = ("idle",)
        self.out = []

    # -- keyboard -----------------------------------------------------------------------------
    def flags(self):
        f = 0x100
        for code in self.device:
            _name, flag, bit = keytable.MODS[code]
            f |= flag | bit
        return f | (CAPS if self.caps else 0)

    def mac(self, code):
        row = self.keys[code]
        if self.physical == "iso" and code in (41, 86):
            return {41: 0x0A, 86: 0x32}[code]
        return row[2]

    def key(self, code, down):
        row = self.keys.get(code)
        if row is None:
            return None
        _ev, _hid, mac, _xkb, _q, cls, fixed = row
        mac = self.mac(code)
        kind = 10 if down else 11
        if cls == "mod":
            if keytable.MODS[code][1] == CAPS:
                if not down:
                    return None
                self.caps = not self.caps
            elif down:
                self.device.add(code)
            else:
                self.device.discard(code)
            return self.emit(f"t=12 k={mac:02x} f={self.flags():x}")
        if cls == "media":
            data1 = fixed << 16 | (0xA if down else 0xB) << 8
            return self.emit(f"t=14 s=8 d={data1:x} f={self.flags():x}")
        extra, cs, ign = 0, [], []
        if cls == "fixed":
            cs = ign = [fixed]
        elif cls == "fn":
            cs = ign = [fixed]
            extra = 0x800000 | (0x200000 if 0xF700 <= fixed <= 0xF703 else 0)
        elif cls == "pad":
            c = fixed or self.levels.get(code, [0])[0]
            cs = ign = [c] if c else []
            extra = 0x200000 | (0x800000 if fixed == 0xF739 else 0)
        elif cls == "char":
            cs, ign = self.character(code, down)
        return self.emit(f"t={kind} k={mac:02x} f={self.flags() | extra:x} c={chars(cs)} i={chars(ign)}")

    def level(self, lv, shift, option):
        # Levels are Base, Shift, Option, Shift+Option; a key with fewer levels falls back.
        present = max((i + 1 for i, c in enumerate(lv) if c), default=0)
        i = (1 if shift else 0) + (2 if option else 0)
        if present <= 2:
            i %= 2
        if present <= 1:
            i = 0
        return lv[i]

    def character(self, code, down):
        lv = self.levels.get(code)
        if lv is None:
            return [], []
        f = self.flags()
        shift, option = bool(f & SHIFT), bool(f & OPTION)
        plain = not f & (CONTROL | COMMAND)
        c = self.level(lv, shift, option)
        ic = self.level(lv, shift, False)
        ign = [ic & ~DEAD_FLAG] if ic else []
        if not c:
            return [], ign
        dead, c = bool(c & DEAD_FLAG), c & ~DEAD_FLAG
        if not down:
            return ([] if dead else [c]), ign
        if dead and plain:
            if self.dead is None:
                self.dead = c
                return [], ign
            first, self.dead = self.dead, None
            return ([first] if first == c else [first, c]), ign
        if self.caps:
            u = chr(c).upper()
            if chr(c).islower() and len(u) == 1:
                c = ord(u)
        if f & CONTROL and (0x40 <= c <= 0x5F or 0x61 <= c <= 0x7A):
            c &= 0x1F
        if self.dead is not None and plain:
            accent, self.dead = self.dead, None
            if c == 0x20:
                return [accent], ign
            composed = unicodedata.normalize("NFC", chr(c) + chr(ACCENTS[accent]))
            if len(composed) == 1:
                return [ord(composed)], ign
            return [accent, c], ign
        return [c], ign

    # -- pointer ------------------------------------------------------------------------------
    def loc(self):
        return self.x, H * 100 - self.y

    def move_to(self, nx, ny):
        nx = min(max(nx, 0), W * 100 - 1)
        ny = min(max(ny, 0), H * 100 - 1)
        if (nx, ny) == (self.x, self.y):
            return
        dx, dy = nx - self.x, ny - self.y
        self.x, self.y = nx, ny
        kind, b = 5, 0
        for button, drag in ((0, 6), (1, 7), (2, 27)):
            if button in self.buttons:
                kind, b = drag, button
                break
        x, y = self.loc()
        self.emit(f"t={kind} b={b} x={x} y={y} dx={dx} dy={dy} n=0 f={self.flags():x}")

    def button(self, b, down):
        if down == (b in self.buttons):
            return
        (self.buttons.add if down else self.buttons.discard)(b)
        kind = {0: (1, 2), 1: (3, 4)}.get(b, (25, 26))[0 if down else 1]
        x, y = self.loc()
        self.emit(f"t={kind} b={b} x={x} y={y} dx=0 dy=0 n=1 f={self.flags():x}")

    def scroll(self, dx, dy, precise, phase):
        x, y = self.loc()
        self.emit(f"t=22 x={x} y={y} dx={dx} dy={dy} p={int(precise)} ph={phase} f={self.flags():x}")

    def magnify(self, m, phase):
        x, y = self.loc()
        self.emit(f"t=30 x={x} y={y} m={m} ph={phase} f={self.flags():x}")

    def touch_frame(self):
        live = [self.fingers[s] for s in sorted(self.fingers) if self.fingers[s][0] >= 0]
        st = self.state
        if len(live) != 2:
            if st[0] == "scroll":
                self.scroll(0, 0, True, 8)
            elif st[0] == "magnify":
                self.magnify(0, 8)
            if not live:
                self.state = ("idle",)
            elif len(live) == 1 and st[0] in ("idle", "one"):
                fid, fx, fy = live[0]
                if st[0] == "one" and st[1] == fid and (fx, fy) != st[2:]:
                    self.move_to(self.x + fx - st[2], self.y + fy - st[3])
                self.state = ("one", fid, fx, fy)
            else:
                self.state = ("lifting",)
            return
        (_, ax, ay), (_, bx, by) = live
        cx, cy = (ax + bx) // 2, (ay + by) // 2
        d = max(int(((ax - bx) ** 2 + (ay - by) ** 2) ** 0.5), 1)
        while d * d > (ax - bx) ** 2 + (ay - by) ** 2:
            d -= 1
        while (d + 1) ** 2 <= (ax - bx) ** 2 + (ay - by) ** 2:
            d += 1
        d = max(d, 1)

        def ratio(new, old):
            q = abs(new - old) * 10000 // old
            return q if new >= old else -q

        if st[0] in ("idle", "one"):
            self.state = ("pending", cx, cy, d)
        elif st[0] == "pending":
            _, x0, y0, d0 = st
            mv, pz = abs(cx - x0) + abs(cy - y0), abs(d - d0)
            if max(mv, pz) < THRESHOLD:
                return
            if mv >= pz:
                self.scroll(cx - x0, cy - y0, True, 1)
                self.state = ("scroll", cx, cy)
            else:
                self.magnify(ratio(d, d0), 1)
                self.state = ("magnify", d)
        elif st[0] == "scroll":
            if (cx, cy) != st[1:]:
                self.scroll(cx - st[1], cy - st[2], True, 4)
            self.state = ("scroll", cx, cy)
        elif st[0] == "magnify":
            if d != st[1]:
                self.magnify(ratio(d, st[1]), 4)
            self.state = ("magnify", d)

    # -- frames -------------------------------------------------------------------------------
    def emit(self, line):
        self.out.append(line)

    def frame(self, events):
        """One QMP input-send-event call: QEMU delivers it to the guest as one SYN report."""
        pend = [None, None]
        rel = [0, 0]
        touched = False
        for ev in events:
            t, d = ev["type"], ev["data"]
            if t == "key":
                code = qcode_evdev(d["key"]["data"])
                # A key with no Mac equivalent produces no NSEvent: the guest's UNSUPPORTED
                # record for it then fails the run with reason "unsupported".
                self.key(code, d["down"])
            elif t == "rel":
                rel["xy".index(d["axis"])] += d["value"] * 100
            elif t == "abs":
                size = W if d["axis"] == "x" else H
                pend["xy".index(d["axis"])] = d["value"] * size * 100 // ABS_MAX
            elif t == "btn":
                b = d["button"]
                if b.startswith("wheel"):
                    if d["down"]:
                        self.flush(pend, rel)
                        pend, rel = [None, None], [0, 0]
                        v = 1 if b == "wheel-up" else -1
                        self.scroll(0, -v * 100, False, 0)
                    continue
                self.flush(pend, rel)
                pend, rel = [None, None], [0, 0]
                self.button({"left": 0, "right": 1, "middle": 2}[b], d["down"])
            elif t == "mtt":
                touched = True
                f = self.fingers.setdefault(d["slot"], [-1, 0, 0])
                if d["type"] == "data":
                    size = W if d["axis"] == "x" else H
                    f["xy".index(d["axis"]) + 1] = d["value"] * size * 100 // ABS_MAX
                else:
                    f[0] = d["tracking-id"]
        if touched:
            self.touch_frame()
        else:
            self.flush(pend, rel)

    def flush(self, pend, rel):
        nx = (self.x if pend[0] is None else pend[0]) + rel[0]
        ny = (self.y if pend[1] is None else pend[1]) + rel[1]
        self.move_to(nx, ny)


_QCODES = None


def qcode_evdev(q):
    global _QCODES
    if _QCODES is None:
        _QCODES = {row[4]: row[0] for row in keytable.KEYS if row[4]}
        _QCODES[keytable.END_MARKER[1]] = keytable.END_MARKER[0]
    return _QCODES.get(q)  # None: a key the table does not know (no NSEvent)


def run(vector_text):
    layout, _device, frames = parse(vector_text)
    m = Model(layout)
    end = keytable.END_MARKER[0]
    for f in frames:
        if isinstance(f, float):
            continue
        if f[0]["type"] == "key" and qcode_evdev(f[0]["data"]["key"]["data"]) == end:
            break
        m.frame(f)
    return m.out


def expected(lines):
    """T0 record lines: challenge echo, one DATA per NSEvent, then the end."""
    out = ["T0 BOOT 14", "T0 START 1", "T0 DATA 1 1 CHALLENGE"]
    n = 2
    for line in lines:
        out.append(f"T0 DATA 1 {n} {line.encode().hex()}")
        n += 1
    return out + ["T0 EXIT 1 0", "T0 CLEAN 0 0", "T0 END"]


def main():
    ap = argparse.ArgumentParser(description="X04 reference model")
    ap.add_argument("vector")
    ap.add_argument("--expect", help="write the T0 expected-lines JSON here")
    ap.add_argument("--lines", action="store_true", help="print the NSEvent lines")
    a = ap.parse_args()
    lines = run(Path(a.vector).read_text())
    if a.lines:
        print("\n".join(lines))
    if a.expect:
        Path(a.expect).write_text(json.dumps(expected(lines), indent=1) + "\n")


if __name__ == "__main__":
    main()
