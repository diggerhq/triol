"""A tiny original 2D rasterizer with interchangeable anti-aliasing.

Every shape reports whether a sample point lies inside it. A pixel's coverage is
the fraction of its sub-pixel samples inside; colour then blends in 8-bit sRGB.
The sampling pattern is the only thing that changes between the `grid4`,
`rooks8` and `grid8` rasterizers, so two renders of one scene differ only in
anti-aliasing. That is the positive case for the comparator (E03).

Shapes (all coordinates in pixels, y down, floats allowed):
  {"op":"rect","x","y","w","h","color"}            axis-aligned rectangle
  {"op":"rrect","x","y","w","h","r","color"}       rounded rectangle
  {"op":"ellipse","cx","cy","rx","ry","color"}
  {"op":"poly","pts":[[x,y],...],"color"}          even-odd polygon
  {"op":"line","pts":[[x,y],...],"width","color"}  polyline of round-capped segments
  {"op":"text","x","y","size","text","color"}      original stroke font, (x,y) = top-left, size = cap height
  {"op":"hgrad","x","y","w","h","from","to"}       horizontal linear gradient fill
Colours are [r,g,b] or [r,g,b,a].
"""
from __future__ import annotations

import math

from .png import Image

PATTERNS = {
    "grid4": [((i + 0.5) / 4, (j + 0.5) / 4) for j in range(4) for i in range(4)],
    # 8 "rooks": one sample per row and column, scrambled order
    "rooks8": [((i + 0.5) / 8, (p + 0.5) / 8) for i, p in enumerate((5, 2, 7, 0, 3, 6, 1, 4))],
    "grid8": [((i + 0.5) / 8, (j + 0.5) / 8) for j in range(8) for i in range(8)],
}

# Original stroke font on a 4 x 6 grid (y down). Polylines per glyph.
_O = [[(1, 0), (3, 0), (4, 1), (4, 5), (3, 6), (1, 6), (0, 5), (0, 1), (1, 0)]]
_P = [[(0, 6), (0, 0), (3, 0), (4, 1), (4, 2), (3, 3), (0, 3)]]
FONT: dict[str, list[list[tuple[int, int]]]] = {
    "A": [[(0, 6), (0, 2), (2, 0), (4, 2), (4, 6)], [(0, 3), (4, 3)]],
    "B": [[(0, 0), (0, 6), (3, 6), (4, 5), (4, 4), (3, 3), (0, 3)], [(0, 0), (3, 0), (4, 1), (4, 2), (3, 3)]],
    "C": [[(4, 1), (3, 0), (1, 0), (0, 1), (0, 5), (1, 6), (3, 6), (4, 5)]],
    "D": [[(0, 0), (0, 6), (2, 6), (4, 4), (4, 2), (2, 0), (0, 0)]],
    "E": [[(4, 0), (0, 0), (0, 6), (4, 6)], [(0, 3), (3, 3)]],
    "F": [[(4, 0), (0, 0), (0, 6)], [(0, 3), (3, 3)]],
    "G": [[(4, 1), (3, 0), (1, 0), (0, 1), (0, 5), (1, 6), (3, 6), (4, 5), (4, 3), (2, 3)]],
    "H": [[(0, 0), (0, 6)], [(4, 0), (4, 6)], [(0, 3), (4, 3)]],
    "I": [[(1, 0), (3, 0)], [(2, 0), (2, 6)], [(1, 6), (3, 6)]],
    "J": [[(1, 0), (4, 0)], [(3, 0), (3, 5), (2, 6), (1, 6), (0, 5)]],
    "K": [[(0, 0), (0, 6)], [(4, 0), (0, 4)], [(1, 3), (4, 6)]],
    "L": [[(0, 0), (0, 6), (4, 6)]],
    "M": [[(0, 6), (0, 0), (2, 3), (4, 0), (4, 6)]],
    "N": [[(0, 6), (0, 0), (4, 6), (4, 0)]],
    "O": _O,
    "P": _P,
    "Q": _O + [[(2, 4), (4, 6)]],
    "R": _P + [[(2, 3), (4, 6)]],
    "S": [[(4, 1), (3, 0), (1, 0), (0, 1), (0, 2), (1, 3), (3, 3), (4, 4), (4, 5), (3, 6), (1, 6), (0, 5)]],
    "T": [[(0, 0), (4, 0)], [(2, 0), (2, 6)]],
    "U": [[(0, 0), (0, 5), (1, 6), (3, 6), (4, 5), (4, 0)]],
    "V": [[(0, 0), (2, 6), (4, 0)]],
    "W": [[(0, 0), (1, 6), (2, 3), (3, 6), (4, 0)]],
    "X": [[(0, 0), (4, 6)], [(4, 0), (0, 6)]],
    "Y": [[(0, 0), (2, 3), (4, 0)], [(2, 3), (2, 6)]],
    "Z": [[(0, 0), (4, 0), (0, 6), (4, 6)]],
    " ": [],
}


def text_advance(size: float) -> float:
    return size


def text_width(text: str, size: float) -> float:
    return len(text) * text_advance(size) - (size / 3 if text else 0)


def _text_segments(op) -> tuple[list, float]:
    s = op["size"] / 6
    width = max(1.0, op["size"] / 7)
    segs = []
    for n, ch in enumerate(op["text"]):
        if ch not in FONT:
            raise ValueError(f"glyph {ch!r} not in font")
        ox = op["x"] + n * text_advance(op["size"])
        for pl in FONT[ch]:
            pts = [(ox + px * s, op["y"] + py * s) for px, py in pl]
            segs += list(zip(pts, pts[1:]))
    return segs, width


def _seg_d2(px, py, a, b):
    (ax, ay), (bx, by) = a, b
    dx, dy = bx - ax, by - ay
    L = dx * dx + dy * dy
    t = 0.0 if L == 0 else max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / L))
    ex, ey = ax + t * dx - px, ay + t * dy - py
    return ex * ex + ey * ey


class _Shape:
    """inside(x, y) for sample points; classify(px, py) -> 0, 1 or None for a whole pixel."""

    def __init__(self, op):
        self.op = op
        k = op["op"]
        c = op.get("color", [0, 0, 0])
        self.rgba = tuple(c) + ((255,) if len(c) == 3 else ())
        if k in ("rect", "hgrad"):
            x0, y0 = op["x"], op["y"]
            self.box = (x0, y0, x0 + op["w"], y0 + op["h"])
        elif k == "rrect":
            self.box = (op["x"], op["y"], op["x"] + op["w"], op["y"] + op["h"])
            self.r = min(op["r"], op["w"] / 2, op["h"] / 2)
        elif k == "ellipse":
            self.box = (op["cx"] - op["rx"], op["cy"] - op["ry"], op["cx"] + op["rx"], op["cy"] + op["ry"])
        elif k == "poly":
            xs, ys = [p[0] for p in op["pts"]], [p[1] for p in op["pts"]]
            self.box = (min(xs), min(ys), max(xs), max(ys))
        elif k in ("line", "text"):
            if k == "line":
                pts = [tuple(p) for p in op["pts"]]
                self.segs, self.hw = list(zip(pts, pts[1:])), op["width"] / 2
            else:
                self.segs, w = _text_segments(op)
                self.hw = w / 2
            xs = [p[0] for s in self.segs for p in s] or [0]
            ys = [p[1] for s in self.segs for p in s] or [0]
            self.box = (min(xs) - self.hw, min(ys) - self.hw, max(xs) + self.hw, max(ys) + self.hw)
            self.hw2 = self.hw * self.hw
        else:
            raise ValueError(f"unknown op {k!r}")
        self.kind = k

    def color_at(self, px: int, py: int):
        if self.kind != "hgrad":
            return self.rgba
        op = self.op
        t = 0.0 if op["w"] <= 1 else min(1.0, max(0.0, (px + 0.5 - op["x"]) / op["w"]))
        a, b = op["from"], op["to"]
        return tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3)) + (255,)

    def inside(self, x: float, y: float) -> bool:
        k, (x0, y0, x1, y1) = self.kind, self.box
        if not (x0 <= x < x1 and y0 <= y < y1):
            return False
        if k in ("rect", "hgrad"):
            return True
        if k == "rrect":
            r = self.r
            cx = min(max(x, x0 + r), x1 - r)
            cy = min(max(y, y0 + r), y1 - r)
            return (x - cx) ** 2 + (y - cy) ** 2 <= r * r
        if k == "ellipse":
            op = self.op
            return ((x - op["cx"]) / op["rx"]) ** 2 + ((y - op["cy"]) / op["ry"]) ** 2 <= 1
        if k == "poly":
            pts, c = self.op["pts"], False
            j = len(pts) - 1
            for i in range(len(pts)):
                (xi, yi), (xj, yj) = pts[i], pts[j]
                if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
                    c = not c
                j = i
            return c
        return any(_seg_d2(x, y, a, b) <= self.hw2 for a, b in self.segs)

    def classify(self, px: int, py: int):
        x0, y0, x1, y1 = self.box
        if px + 1 <= x0 or px >= x1 or py + 1 <= y0 or py >= y1:
            return 0
        k = self.kind
        if k in ("rect", "hgrad"):
            return 1 if (px >= x0 and px + 1 <= x1 and py >= y0 and py + 1 <= y1) else None
        if k in ("line", "text"):
            cx, cy = px + 0.5, py + 0.5
            d = min(math.sqrt(_seg_d2(cx, cy, a, b)) for a, b in self.segs)
            if d > self.hw + 0.71:
                return 0
            if d < self.hw - 0.71:
                return 1
            return None
        if k in ("rrect", "ellipse"):
            corners = [self.inside(px + dx, py + dy) for dx in (0, 0.999) for dy in (0, 0.999)]
            if all(corners) and k == "rrect":
                return 1
        return None


def render(scene: dict, aa: str = "grid4") -> Image:
    """Render {"w","h","bg","ops":[...]} with sampling pattern `aa`."""
    pattern = PATTERNS[aa]
    n = len(pattern)
    w, h = scene["w"], scene["h"]
    bg = tuple(scene.get("bg", [255, 255, 255]))
    img = Image(w, h)
    px = img.px
    for i in range(w * h):
        px[i * 4:i * 4 + 4] = bytes(bg[:3]) + b"\xff"
    for op in scene["ops"]:
        sh = _Shape(op)
        x0, y0, x1, y1 = sh.box
        for py in range(max(0, int(math.floor(y0))), min(h, int(math.ceil(y1)))):
            for pxx in range(max(0, int(math.floor(x0))), min(w, int(math.ceil(x1)))):
                c = sh.classify(pxx, py)
                if c == 0:
                    continue
                if c is None:
                    hits = sum(1 for sx, sy in pattern if sh.inside(pxx + sx, py + sy))
                    if not hits:
                        continue
                    cov = hits / n
                else:
                    cov = 1.0
                col = sh.color_at(pxx, py)
                a = cov * col[3] / 255
                o = (py * w + pxx) * 4
                for k in range(3):
                    px[o + k] = int(px[o + k] * (1 - a) + col[k] * a + 0.5)
    return img
