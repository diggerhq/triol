#!/usr/bin/env python3
"""Compile glyphs.txt into glyphs.inc, the C table trsym.c includes.
Original code (stdlib only). Expands polylines and spokes into lines, dotted
lines into discs and @includes into their primitives.

Usage: glyphs.py [--check]   (--check: exit 1 with GEN_DRIFT if stale)
"""
import math
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
SRC, OUT = os.path.join(ROOT, "glyphs.txt"), os.path.join(ROOT, "glyphs.inc")
MAXPTS = 12
DEFAULT_W = 1.5


class GlyphError(Exception):
    pass


def parse(path):
    glyphs, order = {}, []
    with open(path) as f:
        for ln, line in enumerate(f, 1):
            line = line.split("#", 1)[0].strip()
            if not line:
                continue
            name, _, body = line.partition(":")
            name = name.strip()
            if not name or name in glyphs:
                raise GlyphError(f"line {ln}: empty or duplicate glyph {name!r}")
            prims = []
            for part in body.split(";"):
                tok = part.split()
                if not tok:
                    raise GlyphError(f"line {ln}: empty primitive")
                op, nums, opts = tok[0], [], {}
                for t in tok[1:]:
                    if "=" in t:
                        k, v = t.split("=", 1)
                        opts[k] = v if op.startswith("@") else float(v)
                    else:
                        nums.append(t if op.startswith("@") else float(t))
                prims.append((op, nums, opts, ln))
            glyphs[name] = prims
            order.append(name)
    return glyphs, order


ARITY = {"L": 4, "R": 3, "D": 3, "A": 5, "O": 4, "E": 4, "B": 4, "F": 4, "T": 5, "V": 6}


def expand(name, glyphs, stack=()):
    if name in stack:
        raise GlyphError(f"include cycle at {name}")
    if name not in glyphs:
        raise GlyphError(f"unknown glyph {name}")
    out = []
    for op, nums, opts, ln in glyphs[name]:
        erase = op.startswith("-")
        op = op.lstrip("-")
        if op == "@":
            raise GlyphError(f"line {ln}: write @name without a space")
        if op.startswith("@"):
            s = float(opts.get("s", 1))
            dx, dy = float(opts.get("x", 0)), float(opts.get("y", 0))
            for p in expand(op[1:], glyphs, stack + (name,)):
                out.append(transform(p, s, dx, dy))
            continue
        w = opts.get("w", DEFAULT_W)
        c = opts.get("c", 0.0)
        if op in ARITY and len(nums) != ARITY[op]:
            raise GlyphError(f"line {ln}: {op} takes {ARITY[op]} numbers, got {len(nums)}")
        if op in ("P", "Q", "G") and (len(nums) % 2 or len(nums) < 4):
            raise GlyphError(f"line {ln}: {op} needs point pairs")
        if op == "L":
            out.append(("LINE", erase, nums + [w]))
        elif op in ("P", "Q"):
            pts = list(zip(nums[::2], nums[1::2]))
            if op == "Q":
                pts.append(pts[0])
            for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
                out.append(("LINE", erase, [x0, y0, x1, y1, w]))
        elif op == "G":
            if len(nums) // 2 > MAXPTS:
                raise GlyphError(f"line {ln}: polygon over {MAXPTS} points")
            out.append(("POLY", erase, [len(nums) // 2] + nums))
        elif op == "R":
            out.append(("ARC", erase, nums + [0, 360, w]))
        elif op == "A":
            out.append(("ARC", erase, nums + [w]))
        elif op == "D":
            out.append(("DISC", erase, nums))
        elif op == "O":
            out.append(("ELL", erase, nums + [w]))
        elif op == "E":
            out.append(("ELLF", erase, nums))
        elif op == "B":
            out.append(("BOX", erase, nums + [c]))
        elif op == "F":
            out.append(("FRAME", erase, nums + [c, w]))
        elif op == "T":
            cx, cy, r0, r1, n = nums
            for k in range(int(n)):
                a = 2 * math.pi * k / n - math.pi / 2
                out.append(("LINE", erase, [round(cx + r0 * math.cos(a), 4), round(cy + r0 * math.sin(a), 4),
                                            round(cx + r1 * math.cos(a), 4), round(cy + r1 * math.sin(a), 4), w]))
        elif op == "V":
            x0, y0, x1, y1, n, r = nums
            for k in range(int(n)):
                t = k / (n - 1) if n > 1 else 0
                out.append(("DISC", erase, [round(x0 + (x1 - x0) * t, 4), round(y0 + (y1 - y0) * t, 4), r]))
        else:
            raise GlyphError(f"line {ln}: unknown op {op}")
    return out


def transform(p, s, dx, dy):
    kind, erase, a = p

    def pt(x, y):
        return [round((x - 8) * s + 8 + dx, 4), round((y - 8) * s + 8 + dy, 4)]

    a = list(a)
    if kind == "LINE":
        a = pt(a[0], a[1]) + pt(a[2], a[3]) + [a[4]]
    elif kind == "POLY":
        n = int(a[0])
        a = [n] + [v for i in range(n) for v in pt(a[1 + 2 * i], a[2 + 2 * i])]
    elif kind in ("ARC", "DISC", "ELL", "ELLF"):
        k = {"ARC": 1, "DISC": 1, "ELL": 2, "ELLF": 2}[kind]
        a = pt(a[0], a[1]) + [round(v * s, 4) for v in a[2:2 + k]] + a[2 + k:]
    elif kind in ("BOX", "FRAME"):
        a = pt(a[0], a[1]) + pt(a[2], a[3]) + [round(a[4] * s, 4)] + a[5:]
    return (kind, erase, a)


def fmt(v):
    s = repr(float(v))
    return s + "f"


MAX_PRIMS = 64  # TRSYM_MAX_PRIMS in trsym.c


def render(glyphs, order):
    names = sorted(order)
    lines = ["/* Generated by tools/glyphs.py from glyphs.txt. Do not edit. */\n"]
    lines.append("static const trsym_prim trsym_prims[] = {\n")
    index, n = [], 0
    for name in names:
        prims = expand(name, glyphs)
        if len(prims) > MAX_PRIMS:
            raise GlyphError(f"{name}: {len(prims)} primitives, renderer limit is {MAX_PRIMS}")
        index.append((name, n, len(prims)))
        for kind, erase, a in prims:
            lines.append(f"    {{TRSYM_P_{kind}, {int(erase)}, {{{', '.join(fmt(v) for v in a)}}}}},\n")
        n += len(prims)
    lines.append("};\n\nstatic const trsym_glyph trsym_glyphs[] = {\n")
    for name, first, count in index:
        lines.append(f'    {{"{name}", {first}, {count}}},\n')
    lines.append("};\n")
    return "".join(lines)


def main(argv):
    glyphs, order = parse(SRC)
    text = render(glyphs, order)
    if "--check" in argv:
        with open(OUT) as f:
            if f.read() != text:
                print("GEN_DRIFT: glyphs.inc is stale; run tools/glyphs.py", file=sys.stderr)
                return 1
        print(f"glyphs.inc matches glyphs.txt ({len(order)} glyphs)")
        return 0
    with open(OUT, "w") as f:
        f.write(text)
    print(f"wrote glyphs.inc ({len(order)} glyphs)")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv))
    except GlyphError as e:
        print(f"GLYPH_ERROR: {e}", file=sys.stderr)
        sys.exit(1)
