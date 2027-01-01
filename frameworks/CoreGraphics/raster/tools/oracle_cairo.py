"""Q01-1 host-side oracle: renders vectors/v0.json with Cairo (pycairo) to
binary PGM A8 masks. Runs as its own process; nothing from Cairo is linked
into or copied into the library. Original code, Apache-2.0.

usage: python3 oracle_cairo.py <vectors.json> <outdir> [name...]
"""
import json
import math
import os
import sys

import cairo

CAPS = {"butt": cairo.LINE_CAP_BUTT, "round": cairo.LINE_CAP_ROUND, "square": cairo.LINE_CAP_SQUARE}
JOINS = {"miter": cairo.LINE_JOIN_MITER, "round": cairo.LINE_JOIN_ROUND, "bevel": cairo.LINE_JOIN_BEVEL}
TOLERANCE = 0.01  # device pixels; tighter than Cairo's 0.1 default


def arc(ctx, cx, cy, r, a0, a1, cw):
    # CGPathAddArc semantics: clockwise sweeps with decreasing angle; a line
    # joins the current point to the arc start (cairo's arc does the same).
    if cw:
        ctx.arc_negative(cx, cy, r, a0, a1)
    else:
        ctx.arc(cx, cy, r, a0, a1)


def arc_to(ctx, x1, y1, x2, y2, r):
    # tangent arc written from the CGPathAddArcToPoint definition
    x0, y0 = ctx.get_current_point()
    ux, uy, vx, vy = x0 - x1, y0 - y1, x2 - x1, y2 - y1
    lu, lv = math.hypot(ux, uy), math.hypot(vx, vy)
    cr = (x1 - x0) * vy - (y1 - y0) * vx
    if r == 0 or lu == 0 or lv == 0 or abs(cr) <= 1e-12 * lu * lv:
        ctx.line_to(x1, y1)
        return
    ux, uy, vx, vy = ux / lu, uy / lu, vx / lv, vy / lv
    half = math.acos(max(-1.0, min(1.0, ux * vx + uy * vy))) / 2
    dist = r / math.tan(half)
    t0 = (x1 + ux * dist, y1 + uy * dist)
    t1 = (x1 + vx * dist, y1 + vy * dist)
    bx, by = ux + vx, uy + vy
    lb = math.hypot(bx, by)
    c = (x1 + bx / lb * r / math.sin(half), y1 + by / lb * r / math.sin(half))
    a0 = math.atan2(t0[1] - c[1], t0[0] - c[0])
    a1 = math.atan2(t1[1] - c[1], t1[0] - c[0])
    arc(ctx, c[0], c[1], r, a0, a1, cr < 0)


def build(ctx, path):
    for op in path:
        k, a = op[0], op[1:]
        if k == "M":
            ctx.move_to(*a)
        elif k == "L":
            ctx.line_to(*a)
        elif k == "Q":
            x0, y0 = ctx.get_current_point()
            cx, cy, x, y = a
            ctx.curve_to(x0 + 2 / 3 * (cx - x0), y0 + 2 / 3 * (cy - y0),
                         x + 2 / 3 * (cx - x), y + 2 / 3 * (cy - y), x, y)
        elif k == "C":
            ctx.curve_to(*a)
        elif k == "Z":
            ctx.close_path()
        elif k == "A":
            arc(ctx, a[0], a[1], a[2], a[3], a[4], a[5])
        elif k == "T":
            arc_to(ctx, *a)
        elif k == "R":
            ctx.rectangle(*a)
        elif k == "E":
            x, y, w, h = a
            ctx.save()
            ctx.translate(x + w / 2, y + h / 2)
            ctx.scale(w / 2, h / 2)
            ctx.new_sub_path()
            ctx.arc(0, 0, 1, 0, 2 * math.pi)
            ctx.close_path()
            ctx.restore()
        else:
            raise ValueError("unknown op %r" % k)


def render(vec, defaults):
    w, h = vec.get("size", defaults["size"])
    surf = cairo.ImageSurface(cairo.FORMAT_A8, w, h)
    ctx = cairo.Context(surf)
    ctx.set_tolerance(TOLERANCE)
    ctx.set_antialias(cairo.ANTIALIAS_DEFAULT if vec.get("aa", defaults["aa"]) else cairo.ANTIALIAS_NONE)
    ctx.set_matrix(cairo.Matrix(*vec.get("ctm", defaults["ctm"])))
    build(ctx, vec["path"])
    op = vec["op"]
    if op == "stroke":
        s = vec.get("stroke", {})
        ctx.set_line_width(s.get("width", 1))
        ctx.set_line_cap(CAPS[s.get("cap", "butt")])
        ctx.set_line_join(JOINS[s.get("join", "miter")])
        ctx.set_miter_limit(s.get("miter", 10))
        if s.get("dash"):
            ctx.set_dash(s["dash"], s.get("phase", 0))
        ctx.stroke()
    else:
        ctx.set_fill_rule(cairo.FILL_RULE_EVEN_ODD if op == "eofill" else cairo.FILL_RULE_WINDING)
        ctx.fill()
    surf.flush()
    data, stride = surf.get_data(), surf.get_stride()
    return w, h, b"".join(bytes(data[r * stride:r * stride + w]) for r in range(h))


def main():
    spec = json.load(open(sys.argv[1]))
    out = sys.argv[2]
    only = set(sys.argv[3:])
    os.makedirs(out, exist_ok=True)
    for vec in spec["vectors"]:
        if only and vec["name"] not in only:
            continue
        w, h, px = render(vec, spec["defaults"])
        with open(os.path.join(out, vec["name"] + ".pgm"), "wb") as f:
            f.write(b"P5\n%d %d\n255\n" % (w, h) + px)
    print("cairo", cairo.cairo_version_string(), "pycairo", cairo.version)


if __name__ == "__main__":
    main()
