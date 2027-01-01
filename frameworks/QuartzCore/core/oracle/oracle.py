#!/usr/bin/env python3
"""Independent reference for M03 scene vectors (Python 3 standard library only).

Written from the public Core Animation model and the conventions in
../README.md, not translated from the Rust sources, so that a bug in one is
unlikely to be repeated in the other. It computes, for a scene vector:

  * which 60 Hz ticks must present a frame (the presentation state changed), and
  * the expected image at each named capture, as PNG.

It shares the stub conventions for path coverage and box text with
tests/stubs/graphics.rs, because the real CoreGraphics (Q01) is not on main.

Usage: oracle.py SCENE.json OUTDIR
"""
import json
import math
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.abspath(os.path.join(HERE, "..", "..", "..", "..")))
from qa.visual import png  # noqa: E402

DEFAULTS = {
    "bounds": (0.0, 0.0, 0.0, 0.0), "position": (0.0, 0.0), "anchorPoint": (0.5, 0.5),
    "zPosition": 0.0, "transform": (1.0, 0.0, 0.0, 1.0, 0.0, 0.0), "opacity": 1.0,
    "hidden": False, "backgroundColor": None, "borderWidth": 0.0, "borderColor": (0, 0, 0, 1),
    "cornerRadius": 0.0, "masksToBounds": False,
    "path": None, "fillColor": (0, 0, 0, 1), "strokeColor": None, "lineWidth": 1.0,
    "strokeStart": 0.0, "strokeEnd": 1.0, "fillRule": "non-zero",
    "colors": [], "locations": None, "startPoint": (0.5, 0.0), "endPoint": (0.5, 1.0),
    "string": "", "fontSize": 36.0, "foregroundColor": (1, 1, 1, 1), "alignmentMode": "natural",
}
IMPLICIT = {"bounds", "position", "anchorPoint", "zPosition", "transform", "opacity",
            "backgroundColor", "borderWidth", "borderColor", "cornerRadius", "path",
            "fillColor", "strokeColor", "lineWidth", "strokeStart", "strokeEnd", "colors",
            "locations", "startPoint", "endPoint", "fontSize", "foregroundColor"}
DEFAULT_DURATION = 0.25
FUNCTIONS = {"linear": (0, 0, 1, 1), "easeIn": (0.42, 0, 1, 1), "easeOut": (0, 0, 0.58, 1),
             "easeInEaseOut": (0.42, 0, 0.58, 1), "default": (0.25, 0.1, 0.25, 1)}
# Implicit actions use the default function (documented hypothesis, see README).
IMPLICIT_FUNCTION = FUNCTIONS["default"]


def tup(v):
    if isinstance(v, list) and v and not isinstance(v[0], (list, str)):
        return tuple(float(x) for x in v)
    if isinstance(v, list) and v and isinstance(v[0], list) and not isinstance(v[0][0], str):
        return [tuple(float(x) for x in c) for c in v]
    if isinstance(v, int) and not isinstance(v, bool):
        return float(v)
    return v


# ---- timing -------------------------------------------------------------

def bezier(fn, x):
    """y of the cubic Bezier (0,0) c1 c2 (1,1) at abscissa x, by bisection."""
    x1, y1, x2, y2 = fn
    if x <= 0:
        return 0.0
    if x >= 1:
        return 1.0

    def b(p1, p2, t):
        return 3 * (1 - t) ** 2 * t * p1 + 3 * (1 - t) * t * t * p2 + t ** 3

    lo, hi = 0.0, 1.0
    for _ in range(80):
        mid = (lo + hi) / 2
        if b(x1, x2, mid) < x:
            lo = mid
        else:
            hi = mid
    return b(y1, y2, (lo + hi) / 2)


def progress(anim, t_parent):
    """Iteration progress in [0, 1] before easing, or None when not applied."""
    d = anim.get("duration", 0) or DEFAULT_DURATION
    t = (t_parent - anim["begin"]) * anim.get("speed", 1.0) + anim.get("timeOffset", 0.0)
    rev = anim.get("autoreverses", False)
    cycle = 2 * d if rev else d
    if anim.get("repeatDuration", 0) > 0:
        active = anim["repeatDuration"]
    else:
        active = max(anim.get("repeatCount", 0), 1 if anim.get("repeatCount", 0) <= 0 else 0) * cycle
    fill = anim.get("fillMode", "removed")
    if t < 0:
        if fill not in ("backwards", "both"):
            return None
        t = 0.0
    if t >= active:
        if fill not in ("forwards", "both"):
            return None
        t = active
        f = math.fmod(t, cycle)
        if f == 0 and t > 0:
            f = cycle
    else:
        f = math.fmod(t, cycle)
    if rev and f > d:
        f = cycle - f
    return min(max(f / d, 0.0), 1.0)


def finished(anim, t):
    if not anim.get("removedOnCompletion", True):
        return False
    d = anim.get("duration", 0) or DEFAULT_DURATION
    cycle = 2 * d if anim.get("autoreverses") else d
    n = anim.get("repeatCount", 0) or 1
    active = anim["repeatDuration"] if anim.get("repeatDuration", 0) > 0 else n * cycle
    return (t - anim["begin"]) * anim.get("speed", 1.0) + anim.get("timeOffset", 0.0) >= active


# ---- values -------------------------------------------------------------

def mat_mul(m, n):
    """m first, then n; affine (a, b, c, d, tx, ty) with x' = a x + c y + tx."""
    a, b, c, d, tx, ty = m
    A, B, C, D, TX, TY = n
    return (a * A + b * C, a * B + b * D, c * A + d * C, c * B + d * D,
            tx * A + ty * C + TX, tx * B + ty * D + TY)


def decompose(m):
    a, b, c, d, tx, ty = m
    sx = math.hypot(a, b)
    ra, rb = (a / sx, b / sx) if sx else (1.0, 0.0)
    skew = ra * c + rb * d
    c2, d2 = c - ra * skew, d - rb * skew
    sy = math.hypot(c2, d2)
    if sy:
        c2, d2, skew = c2 / sy, d2 / sy, skew / sy
    if ra * d2 - rb * c2 < 0:
        sx, ra, rb, skew = -sx, -ra, -rb, -skew
    return {"tx": tx, "ty": ty, "sx": sx, "sy": sy, "angle": math.atan2(rb, ra), "skew": skew}


def compose(p):
    s, c = math.sin(p["angle"]), math.cos(p["angle"])
    m = mat_mul(mat_mul((p["sx"], 0, 0, p["sy"], 0, 0), (1, 0, p["skew"], 1, 0, 0)), (c, s, -s, c, 0, 0))
    return m[:4] + (p["tx"], p["ty"])


SUB = {"transform.rotation.z": ("transform", "angle"), "transform.rotation": ("transform", "angle"),
       "transform.scale": ("transform", "scale"), "transform.scale.x": ("transform", "sx"),
       "transform.scale.y": ("transform", "sy"), "transform.translation.x": ("transform", "tx"),
       "transform.translation.y": ("transform", "ty"), "position.x": ("position", 0),
       "position.y": ("position", 1)}


def get_key(props, key):
    if key in SUB:
        base, part = SUB[key]
        v = props[base]
        if base == "position":
            return v[part]
        p = decompose(v)
        return p["sx"] if part == "scale" else p[part]
    return props[key]


def set_key(props, key, v):
    if key in SUB:
        base, part = SUB[key]
        if base == "position":
            q = list(props["position"])
            q[part] = v
            props["position"] = tuple(q)
            return
        p = decompose(props["transform"])
        if part == "scale":
            p["sx"] = p["sy"] = v
        else:
            p[part] = v
        props["transform"] = compose(p)
        return
    props[key] = v


def lerp_value(key, a, b, t):
    if isinstance(a, float):
        return a + (b - a) * t
    if key == "transform":
        pa, pb = decompose(a), decompose(b)
        da = pb["angle"] - pa["angle"]
        if da > math.pi:
            da -= 2 * math.pi
        elif da < -math.pi:
            da += 2 * math.pi
        r = {k: pa[k] + (pb[k] - pa[k]) * t for k in pa}
        r["angle"] = pa["angle"] + da * t
        return compose(r)
    if a is None or b is None or isinstance(a, tuple):
        a = a if a is not None else (0.0, 0.0, 0.0, 0.0)
        b = b if b is not None else (0.0, 0.0, 0.0, 0.0)
        return tuple(x + (y - x) * t for x, y in zip(a, b))
    if isinstance(a, list) and len(a) == len(b):
        return [lerp_value(key, x, y, t) for x, y in zip(a, b)]
    return a if t < 0.5 else b


def apply_anim(anim, t, props):
    p = progress(anim, t)
    if p is None:
        return
    fn = anim.get("function")
    e = bezier(FUNCTIONS[fn] if isinstance(fn, str) else fn, p) if fn else p
    kind = anim["type"]
    if kind == "group":
        d = anim.get("duration", 0) or DEFAULT_DURATION
        for ch in anim["animations"]:
            apply_anim(dict(ch, begin=0.0), e * d, props)
        return
    key = anim["keyPath"]
    if kind == "basic":
        cur = get_key(props, key)
        frm = tup(anim["from"]) if "from" in anim else cur
        to = tup(anim["to"]) if "to" in anim else cur
        set_key(props, key, lerp_value("" if key in SUB else key, frm, to, e))
    elif kind == "keyframe":
        vals = [tup(v) for v in anim["values"]]
        kt = anim.get("keyTimes") or [i / (len(vals) - 1) for i in range(len(vals))]
        if e <= kt[0]:
            v = vals[0]
        elif e >= kt[-1]:
            v = vals[-1]
        else:
            i = max(j for j in range(len(vals) - 1) if kt[j] <= e)
            f = (e - kt[i]) / (kt[i + 1] - kt[i])
            v = lerp_value("" if key in SUB else key, vals[i], vals[i + 1], f)
        set_key(props, key, v)


# ---- the client/server model ---------------------------------------------

KINDS = {"CALayer": "layer", "CAShapeLayer": "shape", "CAGradientLayer": "gradient", "CATextLayer": "text"}


class Model:
    def __init__(self):
        self.layers = {}      # name -> {"kind", "props", "subs", "parent", "anims": [(key, anim)]}
        self.root = None
        self.known = set()    # layers committed at least once

    def turn(self, time, ops):
        stack = []
        implicit = []         # (name, key, from) in this transaction
        before = {}
        disable = False
        duration = None
        pending_anims = []

        def commit():
            for name, key, frm in implicit:
                to = self.layers[name]["props"][key]
                if to != frm:
                    pending_anims.append((name, key, {"type": "basic", "keyPath": key, "from": frm,
                                                      "to": to, "duration": duration or DEFAULT_DURATION,
                                                      "function": IMPLICIT_FUNCTION}))
            for name, key, anim in pending_anims:
                anims = self.layers[name]["anims"]
                anims[:] = [a for a in anims if a[0] != key]
                anims.append((key, dict(anim, begin=anim.get("beginTime", 0) or time)))
            self.known |= set(self.layers)
            implicit.clear()
            before.clear()
            pending_anims.clear()

        for op in ops:
            k = op[0]
            if k == "create":
                self.layers[op[1]] = {"kind": KINDS[op[2]], "props": dict(DEFAULTS), "subs": [],
                                      "parent": None, "anims": []}
            elif k == "set":
                name, key, v = op[1], op[2], tup(op[3])
                props = self.layers[name]["props"]
                if key in IMPLICIT and name in self.known and not disable:
                    if (name, key) not in before:
                        before[(name, key)] = props[key]
                        implicit.append((name, key, props[key]))
                props[key] = v
            elif k == "root":
                self.root = op[1]
            elif k == "add":
                self.layers[op[1]]["subs"].append(op[2])
                self.layers[op[2]]["parent"] = op[1]
            elif k == "anim":
                pending_anims.append((op[1], op[2], op[3]))
            elif k == "begin":
                stack.append(1)
            elif k == "disableActions":
                disable = bool(op[1])
            elif k == "duration":
                duration = float(op[1])
            elif k == "commit":
                stack.pop()
            else:
                raise ValueError(k)
        commit()

    def presentation(self, t):
        pres = {}
        for name, l in self.layers.items():
            l["anims"][:] = [a for a in l["anims"] if not finished(a[1], t)]
            props = dict(l["props"])
            for _, anim in l["anims"]:
                apply_anim(anim, t, props)
            pres[name] = props
        return pres


# ---- rendering ------------------------------------------------------------

S = 4


def inside_rounded(r, rad, x, y):
    x0, y0, w, h = r
    if not (x0 <= x < x0 + w and y0 <= y < y0 + h):
        return False
    rad = min(rad, w / 2, h / 2)
    if rad <= 0:
        return True
    cx = min(max(x, x0 + rad), x0 + w - rad)
    cy = min(max(y, y0 + rad), y0 + h - rad)
    return (x - cx) ** 2 + (y - cy) ** 2 <= rad * rad


def polyline(path):
    subs, cur = [], []
    for el in path:
        if el[0] == "M":
            if len(cur) > 1:
                subs.append(cur)
            cur = [(el[1], el[2])]
        elif el[0] == "L":
            cur.append((el[1], el[2]))
        elif el[0] == "Z":
            cur.append(cur[0])
            subs.append(cur)
            cur = [cur[0]]
        else:
            raise ValueError("curves are not in scene-v0")
    if len(cur) > 1:
        subs.append(cur)
    return subs


def in_fill(path, rule, x, y):
    w = 0
    for poly in polyline(path):
        n = len(poly)
        for i in range(n):
            (ax, ay), (bx, by) = poly[i], poly[(i + 1) % n]
            if (ay <= y) != (by <= y) and x < ax + (y - ay) / (by - ay) * (bx - ax):
                w += 1 if by > ay else -1
    return (w % 2 != 0) if rule == "even-odd" else w != 0


def in_stroke(path, lw, s0, s1, x, y):
    segs = [(p[i], p[i + 1]) for p in polyline(path) for i in range(len(p) - 1)]
    total = sum(math.dist(a, b) for a, b in segs)
    lo, hi = max(0, min(1, s0)) * total, max(0, min(1, s1)) * total
    acc = 0.0
    for a, b in segs:
        ln = math.dist(a, b)
        c0, c1 = max(lo, acc), min(hi, acc + ln)
        if ln > 0 and c1 >= c0:
            pa = (a[0] + (b[0] - a[0]) * (c0 - acc) / ln, a[1] + (b[1] - a[1]) * (c0 - acc) / ln)
            pb = (a[0] + (b[0] - a[0]) * (c1 - acc) / ln, a[1] + (b[1] - a[1]) * (c1 - acc) / ln)
            dx, dy = pb[0] - pa[0], pb[1] - pa[1]
            l2 = dx * dx + dy * dy
            u = 0 if l2 == 0 else max(0, min(1, ((x - pa[0]) * dx + (y - pa[1]) * dy) / l2))
            if (pa[0] + u * dx - x) ** 2 + (pa[1] + u * dy - y) ** 2 <= (lw / 2) ** 2:
                return True
        acc += ln
    return False


def in_text(s, size, align, b, x, y):
    adv = 0.6 * size
    w = adv * len(s)
    x0 = {"right": b[0] + b[2] - w, "center": b[0] + (b[2] - w) / 2}.get(align, b[0])
    top = b[1] + b[3]
    if not (top - 0.8 * size <= y < top - 0.1 * size) or x < x0:
        return False
    i = math.floor((x - x0) / adv)
    if i >= len(s):
        return False
    fx = x - x0 - i * adv
    return s[i] != " " and 0.1 * size <= fx < 0.5 * size


def gradient(colors, locs, t):
    n = len(colors)
    locs = locs if locs and len(locs) == n else [i / (n - 1) if n > 1 else 0 for i in range(n)]
    if t <= locs[0]:
        return colors[0]
    if t >= locs[-1]:
        return colors[-1]
    i = max(j for j in range(n - 1) if locs[j] <= t)
    f = (t - locs[i]) / (locs[i + 1] - locs[i]) if locs[i + 1] > locs[i] else 1
    return tuple(a + (b - a) * f for a, b in zip(colors[i], colors[i + 1]))


def premul(c):
    a = max(0.0, min(1.0, c[3]))
    return [max(0.0, min(1.0, c[0])) * a, max(0.0, min(1.0, c[1])) * a, max(0.0, min(1.0, c[2])) * a, a]


def invert(m):
    a, b, c, d, tx, ty = m
    det = a * d - b * c
    ia, ib, ic, id_ = d / det, -b / det, -c / det, a / det
    return (ia, ib, ic, id_, -(tx * ia + ty * ic), -(tx * ib + ty * id_))


def apply(m, x, y):
    return m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]


class Canvas:
    def __init__(self, w, h):
        self.w, self.h = w, h
        self.px = [[0.0, 0.0, 0.0, 1.0] for _ in range(w * h)]

    def paint(self, m, box, inside, color):
        """Source-over with 4x4 coverage; `box` bounds the shape in layer space."""
        inv = invert(m)
        pts = [apply(m, x, y) for x in (box[0], box[0] + box[2]) for y in (box[1], box[1] + box[3])]
        x0 = max(0, math.floor(min(p[0] for p in pts)))
        x1 = min(self.w, math.ceil(max(p[0] for p in pts)))
        y0 = max(0, math.floor(min(p[1] for p in pts)))
        y1 = min(self.h, math.ceil(max(p[1] for p in pts)))
        for py in range(y0, y1):
            for px in range(x0, x1):
                hits = 0
                for j in range(S):
                    for i in range(S):
                        lx, ly = apply(inv, px + (i + 0.5) / S, py + (j + 0.5) / S)
                        hits += inside(lx, ly)
                if hits:
                    cov = hits / (S * S)
                    src = color(*apply(inv, px + 0.5, py + 0.5))
                    dst = self.px[py * self.w + px]
                    sa = src[3] * cov
                    for k in range(4):
                        dst[k] = src[k] * cov + dst[k] * (1 - sa)


def draw(model, pres, name, parent_m, canvas):
    p = pres[name]
    if p["hidden"]:
        return
    x0, y0, bw, bh = p["bounds"]
    ax, ay = x0 + p["anchorPoint"][0] * bw, y0 + p["anchorPoint"][1] * bh
    m = mat_mul(mat_mul((1, 0, 0, 1, -ax, -ay), p["transform"]), (1, 0, 0, 1) + tuple(p["position"]))
    m = mat_mul(m, parent_m)
    opacity = max(0.0, min(1.0, p["opacity"]))
    target = canvas
    if opacity < 1:
        target = Canvas(canvas.w, canvas.h)
        target.px = [[0.0] * 4 for _ in range(canvas.w * canvas.h)]
    b = p["bounds"]
    rad = max(0.0, p["cornerRadius"])
    kind = model.layers[name]["kind"]
    if p["masksToBounds"]:
        raise ValueError("masksToBounds is not in scene-v0")
    if p["backgroundColor"] is not None and p["backgroundColor"][3] > 0:
        c = premul(p["backgroundColor"])
        target.paint(m, b, lambda x, y: inside_rounded(b, rad, x, y), lambda x, y: c)
    if kind == "gradient" and p["colors"]:
        cols = p["colors"]
        (sx, sy), (ex, ey) = p["startPoint"], p["endPoint"]
        dx, dy = ex - sx, ey - sy
        l2 = dx * dx + dy * dy

        def gcol(x, y):
            u, v = (x - b[0]) / b[2], (y - b[1]) / b[3]
            t = ((u - sx) * dx + (v - sy) * dy) / l2 if l2 else 0
            return premul(gradient(cols, p["locations"], t))
        target.paint(m, b, lambda x, y: inside_rounded(b, 0, x, y), gcol)
    if kind == "shape" and p["path"]:
        path = p["path"]
        pad = 2 * p["lineWidth"] + 1
        xs = [e[i] for e in path for i in (1,) if len(e) > 1]
        ys = [e[i] for e in path for i in (2,) if len(e) > 2]
        box = (min(xs + [b[0]]) - pad, min(ys + [b[1]]) - pad,
               max(xs + [b[0] + b[2]]) - min(xs + [b[0]]) + 2 * pad,
               max(ys + [b[1] + b[3]]) - min(ys + [b[1]]) + 2 * pad)
        if p["fillColor"] is not None:
            c = premul(p["fillColor"])
            target.paint(m, box, lambda x, y: in_fill(path, p["fillRule"], x, y), lambda x, y: c)
        if p["strokeColor"] is not None and p["lineWidth"] > 0:
            c = premul(p["strokeColor"])
            target.paint(m, box, lambda x, y: in_stroke(path, p["lineWidth"], p["strokeStart"], p["strokeEnd"], x, y),
                         lambda x, y: c)
    if kind == "text" and p["string"] and p["foregroundColor"] is not None:
        c = premul(p["foregroundColor"])
        target.paint(m, b, lambda x, y: in_text(p["string"], p["fontSize"], p["alignmentMode"], b, x, y),
                     lambda x, y: c)
    subs = sorted(model.layers[name]["subs"], key=lambda s: pres[s]["zPosition"])
    for s in subs:
        draw(model, pres, s, m, target)
    if p["borderWidth"] > 0 and p["borderColor"] is not None:
        w = p["borderWidth"]
        inner = (b[0] + w, b[1] + w, b[2] - 2 * w, b[3] - 2 * w)
        c = premul(p["borderColor"])
        target.paint(m, b, lambda x, y: inside_rounded(b, rad, x, y) and not (
            inner[2] > 0 and inner[3] > 0 and inside_rounded(inner, max(rad - w, 0), x, y)), lambda x, y: c)
    if target is not canvas:
        for d, s in zip(canvas.px, target.px):
            sa = s[3] * opacity
            for k in range(4):
                d[k] = s[k] * opacity + d[k] * (1 - sa)


def render(model, pres, w, h):
    cv = Canvas(w, h)
    if model.root:
        draw(model, pres, model.root, (1, 0, 0, -1, 0, h), cv)   # y-up layer space to screen
    img = png.Image(w, h)
    for y in range(h):
        for x in range(w):
            r, g, b, _ = cv.px[y * w + x]
            img.set(x, y, tuple(int(math.floor(max(0, min(1, c)) * 255 + 0.5)) for c in (r, g, b)) + (255,))
    return img


def main(argv):
    scene = json.load(open(argv[1]))
    out = argv[2]
    os.makedirs(out, exist_ok=True)
    hz, n, w, h = scene["tick_hz"], scene["ticks"], scene["width"], scene["height"]
    caps = {c["tick"]: c["name"] for c in scene["captures"]}
    model = Model()
    turns = list(scene["turns"])
    presented, prev = [], None
    for k in range(n):
        now = k / hz
        while turns and turns[0]["time"] <= now:
            t = turns.pop(0)
            model.turn(t["time"], t["ops"])
        pres = model.presentation(now)
        state = (model.root, {nm: (l["parent"], tuple(l["subs"])) for nm, l in model.layers.items()}, pres)
        if state != prev:
            presented.append(k)
        prev = state
        if k in caps:
            png.write(os.path.join(out, caps[k] + ".png"), render(model, pres, w, h))
    json.dump({"v": 0, "scene": scene["name"], "ticks": n, "frames_presented": len(presented),
               "presented_ticks": presented}, open(os.path.join(out, "frames.json"), "w"))
    print(f"oracle: {len(presented)} frames of {n} ticks; {len(caps)} captures")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
