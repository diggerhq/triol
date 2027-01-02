#!/usr/bin/env python3
"""Render the Q01 scene file with Cairo, as an independent proxy oracle.

usage: oracle_cairo.py SCENES OUTDIR

Writes OUTDIR/NAME.png (straight RGBA, qa/visual/png.py) for every scene and
OUTDIR/MANIFEST.json with the cairo version and file hashes. The scene
semantics follow CoreGraphics as documented in scenes/README.md: user space
is y-up, shapes and clips bound every blend mode, global alpha scales the
source, layers composite with the gstate in force at BeginTransparencyLayer.
This is a proxy for the Mac reference, not a substitute: see README.md.
Original code (Q01)."""
import hashlib
import json
import math
import os
import sys

import cairo

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "..", ".."))  # repo root
from qa.visual import png  # noqa: E402  (E03)

BLEND = {
    "normal": cairo.OPERATOR_OVER, "multiply": cairo.OPERATOR_MULTIPLY, "screen": cairo.OPERATOR_SCREEN,
    "overlay": cairo.OPERATOR_OVERLAY, "darken": cairo.OPERATOR_DARKEN, "lighten": cairo.OPERATOR_LIGHTEN,
    "colordodge": cairo.OPERATOR_COLOR_DODGE, "colorburn": cairo.OPERATOR_COLOR_BURN,
    "softlight": cairo.OPERATOR_SOFT_LIGHT, "hardlight": cairo.OPERATOR_HARD_LIGHT,
    "difference": cairo.OPERATOR_DIFFERENCE, "exclusion": cairo.OPERATOR_EXCLUSION,
    "hue": cairo.OPERATOR_HSL_HUE, "saturation": cairo.OPERATOR_HSL_SATURATION,
    "color": cairo.OPERATOR_HSL_COLOR, "luminosity": cairo.OPERATOR_HSL_LUMINOSITY,
    "clear": cairo.OPERATOR_CLEAR, "copy": cairo.OPERATOR_SOURCE, "sourcein": cairo.OPERATOR_IN,
    "sourceout": cairo.OPERATOR_OUT, "sourceatop": cairo.OPERATOR_ATOP, "destover": cairo.OPERATOR_DEST_OVER,
    "destin": cairo.OPERATOR_DEST_IN, "destout": cairo.OPERATOR_DEST_OUT, "destatop": cairo.OPERATOR_DEST_ATOP,
    "xor": cairo.OPERATOR_XOR, "pluslighter": cairo.OPERATOR_ADD,
}


def image_surface(name):
    """The same procedural images as tests/harness.c, as Cairo surfaces.
    Returns (surface, is_mask)."""
    if name == "checker":
        w = h = 8
        s = cairo.ImageSurface(cairo.FORMAT_ARGB32, w, h)
        buf, st = s.get_data(), s.get_stride()
        for y in range(h):
            for x in range(w):
                if x < 2 and y < 2:
                    r, g, b, a = 0, 128, 0, 128
                elif ((x >> 1) + (y >> 1)) & 1:
                    r, g, b, a = 220, 40, 40, 255
                else:
                    r, g, b, a = 40, 40, 200, 255
                buf[y * st + x * 4:y * st + x * 4 + 4] = bytes((b, g, r, a))  # premultiplied BGRA (LE)
        s.mark_dirty()
        return s, False
    if name == "ramp":
        w = h = 16
        s = cairo.ImageSurface(cairo.FORMAT_ARGB32, w, h)
        buf, st = s.get_data(), s.get_stride()
        for y in range(h):
            for x in range(w):
                buf[y * st + x * 4:y * st + x * 4 + 4] = bytes((128, y * 16 + 8, x * 16 + 8, 255))
        s.mark_dirty()
        return s, False
    if name == "mask":
        w = h = 8
        s = cairo.ImageSurface(cairo.FORMAT_A8, w, h)
        buf, st = s.get_data(), s.get_stride()
        for y in range(h):
            for x in range(w):
                buf[y * st + x] = 255 - (x + y) * 255 // 14  # image mask: sample 0 paints
        s.mark_dirty()
        return s, True
    raise SystemExit(f"oracle: unknown image {name}")


class State:
    def __init__(self):
        self.fill = (0, 0, 0, 1)
        self.stroke = (0, 0, 0, 1)
        self.alpha = 1.0
        self.blend = "normal"
        self.interp = "default"

    def copy(self):
        n = State()
        n.__dict__.update(self.__dict__)
        return n


class Renderer:
    def __init__(self, w, h):
        self.w, self.h = w, h
        self.surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, w, h)
        self.cr = cairo.Context(self.surf)
        self.cr.set_matrix(cairo.Matrix(1, 0, 0, -1, 0, h))  # CG user space: y up
        self.cr.set_tolerance(0.1)
        self.cr.set_miter_limit(10)
        self.cr.set_line_width(1)
        self.st = State()
        self.stack = []   # State per save / layer
        self.layers = []  # State in force at each BeginTransparencyLayer

    # -- painting primitives --
    def _solid(self, rgba):
        r, g, b, a = rgba
        self.cr.set_source_rgba(r, g, b, a * self.st.alpha)

    def _fill(self, eo, rgba):
        cr = self.cr
        cr.set_fill_rule(cairo.FILL_RULE_EVEN_ODD if eo else cairo.FILL_RULE_WINDING)
        self._solid(rgba)
        if self.st.blend == "normal":
            cr.set_operator(cairo.OPERATOR_OVER)
            cr.fill_preserve()
        else:  # bounded: shape acts as a clip on the blend result
            cr.save()
            cr.clip_preserve()
            cr.set_operator(BLEND[self.st.blend])
            cr.paint()
            cr.restore()

    def _stroke(self, rgba):
        cr = self.cr
        if self.st.blend == "normal":
            self._solid(rgba)
            cr.set_operator(cairo.OPERATOR_OVER)
            cr.stroke_preserve()
            return
        # coverage of the stroke as an alpha mask, then mask the blend; for the
        # PDF blend modes (S in m) op D equals lerp(D, S op D, m). No scene
        # combines this with a clip (the clip would apply twice).
        cr.push_group_with_content(cairo.CONTENT_ALPHA)
        cr.set_source_rgba(0, 0, 0, 1)
        cr.set_operator(cairo.OPERATOR_OVER)
        cr.stroke_preserve()
        m = cr.pop_group()
        self._solid(rgba)
        cr.set_operator(BLEND[self.st.blend])
        cr.mask(m)

    def _paint_source(self, alpha):
        cr = self.cr
        cr.set_operator(BLEND[self.st.blend])
        if alpha >= 1:
            cr.paint()
        else:
            cr.paint_with_alpha(alpha)

    # -- ops --
    def op(self, t):
        cr, o = self.cr, t[0]
        f = [float(x) for x in t[1:] if _isnum(x)]
        if o == "ctm":
            cr.transform(cairo.Matrix(*f[:6]))
        elif o == "translate":
            cr.translate(f[0], f[1])
        elif o == "scale":
            cr.scale(f[0], f[1])
        elif o == "rotate":
            cr.rotate(math.radians(f[0]))
        elif o == "save":
            self.stack.append(self.st.copy())
            cr.save()
        elif o == "restore":
            if self.stack:
                self.st = self.stack.pop()
                cr.restore()
        elif o == "fill":
            self.st.fill = tuple(f[:4])
        elif o == "stroke":
            self.st.stroke = tuple(f[:4])
        elif o == "gray":
            self.st.fill = (f[0], f[0], f[0], f[1])
        elif o == "lw":
            cr.set_line_width(f[0])
        elif o == "cap":
            cr.set_line_cap({"butt": cairo.LINE_CAP_BUTT, "round": cairo.LINE_CAP_ROUND,
                             "square": cairo.LINE_CAP_SQUARE}[t[1]])
        elif o == "join":
            cr.set_line_join({"miter": cairo.LINE_JOIN_MITER, "round": cairo.LINE_JOIN_ROUND,
                              "bevel": cairo.LINE_JOIN_BEVEL}[t[1]])
        elif o == "miter":
            cr.set_miter_limit(f[0])
        elif o == "dash":
            cr.set_dash(f[1:], f[0])
        elif o == "alpha":
            self.st.alpha = min(1.0, max(0.0, f[0]))
        elif o == "blend":
            self.st.blend = t[1]
        elif o == "aa":
            cr.set_antialias(cairo.ANTIALIAS_DEFAULT if f[0] else cairo.ANTIALIAS_NONE)
        elif o == "interp":
            self.st.interp = t[1]
        elif o == "move":
            cr.move_to(f[0], f[1])
        elif o == "line":
            if cr.has_current_point():
                cr.line_to(f[0], f[1])
        elif o == "quad":
            x0, y0 = cr.get_current_point()
            cx, cy, x, y = f
            cr.curve_to(x0 + 2 / 3 * (cx - x0), y0 + 2 / 3 * (cy - y0),
                        x + 2 / 3 * (cx - x), y + 2 / 3 * (cy - y), x, y)
        elif o == "curve":
            cr.curve_to(*f[:6])
        elif o == "close":
            cr.close_path()
        elif o == "rect":
            cr.rectangle(*f[:4])
        elif o == "ellipse":
            x, y, w, h = f
            cr.new_sub_path()
            cr.save()
            cr.translate(x + w / 2, y + h / 2)
            cr.scale(w / 2, h / 2)
            cr.arc(0, 0, 1, 0, 2 * math.pi)
            cr.restore()
            cr.close_path()
        elif o == "arc":
            cx, cy, r, a0, a1, cw = f
            (cr.arc_negative if cw else cr.arc)(cx, cy, r, math.radians(a0), math.radians(a1))
        elif o == "arcto":
            self._arcto(*f)
        elif o == "draw":
            m = t[1]
            if m in ("fill", "fillstroke"):
                self._fill(False, self.st.fill)
            if m in ("eofill", "eofillstroke"):
                self._fill(True, self.st.fill)
            if m in ("stroke", "fillstroke", "eofillstroke"):
                self._stroke(self.st.stroke)
            cr.new_path()
        elif o in ("fillrect", "strokerect", "clearrect"):
            cr.new_path()  # CG draws these without touching the context path; scenes never mix
            cr.rectangle(*f[:4])
            if o == "fillrect":
                self._fill(False, self.st.fill)
            elif o == "strokerect":
                self._stroke(self.st.stroke)
            else:
                saved = self.st.blend
                self.st.blend = "clear"
                self._fill(False, self.st.fill)
                self.st.blend = saved
            cr.new_path()
        elif o in ("clip", "eoclip"):
            cr.set_fill_rule(cairo.FILL_RULE_EVEN_ODD if o == "eoclip" else cairo.FILL_RULE_WINDING)
            cr.clip()
        elif o == "cliprect":
            cr.new_path()
            cr.set_fill_rule(cairo.FILL_RULE_WINDING)
            cr.rectangle(*f[:4])
            cr.clip()
        elif o in ("lgrad", "rgrad"):
            k = 6 if o == "rgrad" else 4
            geo, opts, n = f[:k], int(f[k]), int(f[k + 1])
            pat = cairo.RadialGradient(*geo) if o == "rgrad" else cairo.LinearGradient(*geo)
            for i in range(n):
                loc, r, g, b, a = f[k + 2 + i * 5:k + 7 + i * 5]
                pat.add_color_stop_rgba(loc, r, g, b, a)
            if opts not in (0, 3):
                raise SystemExit("oracle: one-sided gradient extension is not modelled")
            pat.set_extend(cairo.EXTEND_PAD if opts == 3 else cairo.EXTEND_NONE)
            cr.new_path()
            cr.set_source(pat)
            self._paint_source(self.st.alpha)
        elif o == "image":
            self._image(t[1], *f[:4])
        elif o == "beginlayer":
            self.layers.append(self.st.copy())
            cr.save()
            cr.push_group()
            self.st.alpha, self.st.blend = 1.0, "normal"
        elif o == "endlayer":
            if self.layers:
                pat = cr.pop_group()
                self.st = self.layers.pop()
                cr.set_source(pat)
                self._paint_source(self.st.alpha)
                cr.restore()
        else:
            raise SystemExit(f"oracle: unknown op {o}")

    def _arcto(self, x1, y1, x2, y2, r):
        cr = self.cr
        x0, y0 = cr.get_current_point()
        v1x, v1y, v2x, v2y = x0 - x1, y0 - y1, x2 - x1, y2 - y1
        l1, l2 = math.hypot(v1x, v1y), math.hypot(v2x, v2y)
        v1x, v1y, v2x, v2y = v1x / l1, v1y / l1, v2x / l2, v2y / l2
        cross = v1x * v2y - v1y * v2x
        if abs(cross) < 1e-9:
            cr.line_to(x1, y1)
            return
        half = math.acos(max(-1.0, min(1.0, v1x * v2x + v1y * v2y))) / 2
        d = r / math.tan(half)
        t1 = (x1 + v1x * d, y1 + v1y * d)
        t2 = (x1 + v2x * d, y1 + v2y * d)
        bx, by = v1x + v2x, v1y + v2y
        bl = math.hypot(bx, by)
        cd = r / math.sin(half)
        cx, cy = x1 + bx / bl * cd, y1 + by / bl * cd
        a1 = math.atan2(t1[1] - cy, t1[0] - cx)
        a2 = math.atan2(t2[1] - cy, t2[0] - cx)
        cr.line_to(*t1)
        # direction of travel turns left (ccw, increasing angle) when cross < 0
        (cr.arc if cross < 0 else cr.arc_negative)(cx, cy, r, a1, a2)

    def _image(self, name, x, y, w, h):
        cr = self.cr
        surf, is_mask = image_surface(name)
        iw, ih = surf.get_width(), surf.get_height()
        cr.save()
        cr.new_path()
        cr.set_fill_rule(cairo.FILL_RULE_WINDING)
        cr.rectangle(x, y, w, h)
        cr.clip()
        cr.translate(x, y + h)
        cr.scale(w / iw, -h / ih)
        pat = cairo.SurfacePattern(surf)
        pat.set_filter(cairo.FILTER_NEAREST if self.st.interp == "none" else cairo.FILTER_BILINEAR)
        pat.set_extend(cairo.EXTEND_PAD)
        if is_mask:
            self._solid(self.st.fill)
            cr.set_operator(BLEND[self.st.blend])
            cr.mask(pat)
        else:
            cr.set_source(pat)
            self._paint_source(self.st.alpha)
        cr.restore()

    def result(self):
        self.surf.flush()
        buf, st = self.surf.get_data(), self.surf.get_stride()
        img = png.Image(self.w, self.h)
        for y in range(self.h):
            for x in range(self.w):
                b, g, r, a = buf[y * st + x * 4:y * st + x * 4 + 4]
                img.px[(y * self.w + x) * 4:(y * self.w + x) * 4 + 4] = bytes(unpremultiply(r, g, b, a))
        return img


def unpremultiply(r, g, b, a):
    """Premultiplied 8-bit to straight 8-bit; shared with tools/grade.py."""
    if a == 0:
        return (0, 0, 0, 0)
    return (min(255, (r * 255 + a // 2) // a), min(255, (g * 255 + a // 2) // a),
            min(255, (b * 255 + a // 2) // a), a)


def _isnum(s):
    try:
        float(s)
        return True
    except ValueError:
        return False


def parse(path):
    """Yield (name, w, h, [tokens...]) per scene."""
    cur = None
    for line in open(path):
        line = line.split("#", 1)[0].split()
        if not line:
            continue
        if line[0] == "scene":
            cur = (line[1], int(line[2]), int(line[3]), [])
        elif line[0] == "end":
            yield cur
            cur = None
        else:
            cur[3].append(line)


def main(argv):
    if len(argv) != 3:
        print(__doc__)
        return 2
    scenes, out = argv[1], argv[2]
    os.makedirs(out, exist_ok=True)
    files = {}
    for name, w, h, ops in parse(scenes):
        r = Renderer(w, h)
        for t in ops:
            r.op(t)
        p = os.path.join(out, name + ".png")
        png.write(p, r.result())
        files[name + ".png"] = hashlib.sha256(open(p, "rb").read()).hexdigest()
    man = {
        "v": 1,
        "oracle": "cairo",
        "cairo_version": cairo.cairo_version_string(),
        "pycairo_version": cairo.version,
        "scenes_sha256": hashlib.sha256(open(scenes, "rb").read()).hexdigest(),
        "renderer": "tools/oracle_cairo.py",
        "files": files,
    }
    with open(os.path.join(out, "MANIFEST.json"), "w") as fh:
        json.dump(man, fh, indent=2, sort_keys=True)
        fh.write("\n")
    print(f"oracle: {len(files)} scenes, cairo {man['cairo_version']}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
