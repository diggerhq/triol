#!/usr/bin/env python3
"""U10 role grader: checks rendered scenes against roles.json.

Usage: grade.py roles.json SCENE.json... (each SCENE.json names its .ppm
sibling). Prints a JSON verdict; exit 0 pass, 1 fail, 2 usage.
Standard library only.
"""
import json
import os
import sys


def read_ppm(path):
    with open(path, "rb") as f:
        data = f.read()
    parts, pos = [], 0
    while len(parts) < 4:
        while data[pos:pos + 1].isspace():
            pos += 1
        start = pos
        while not data[pos:pos + 1].isspace():
            pos += 1
        parts.append(data[start:pos])
    if parts[0] != b"P6" or parts[3] != b"255":
        raise ValueError("not an 8-bit P6 file")
    w, h = int(parts[1]), int(parts[2])
    pix = data[pos + 1:]
    if len(pix) != w * h * 3:
        raise ValueError("short pixel data")
    return w, h, pix


def lin(c):
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def luminance(rgb):
    r, g, b = (lin(v) for v in rgb)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a, b):
    la, lb = sorted((luminance(a), luminance(b)), reverse=True)
    return (la + 0.05) / (lb + 0.05)


def pixels(img, scale, rect, inset=1):
    w, h, pix = img
    x, y, rw, rh = (int(v * scale) for v in rect)
    out = []
    for yy in range(y + inset, min(h, y + rh) - inset):
        for xx in range(x + inset, min(w, x + rw) - inset):
            i = (yy * w + xx) * 3
            out.append((pix[i] / 255, pix[i + 1] / 255, pix[i + 2] / 255))
    return out


def mean(px):
    n = len(px)
    return tuple(sum(p[k] for p in px) / n for k in range(3)) if n else (0.0, 0.0, 0.0)


def dist(a, b):
    return max(abs(a[k] - b[k]) for k in range(3))


def grade_scene(roles, scene_path, errors):
    with open(scene_path) as f:
        scene = json.load(f)
    if scene.get("v") != 0:
        errors.append({"code": "SCENE_VERSION", "where": scene_path})
        return None
    img = read_ppm(os.path.splitext(scene_path)[0] + ".ppm")
    app, scale = scene["appearance"], scene["scale"]
    colors = {r["role"]: mean(pixels(img, scale, r["rect"])) for r in scene["regions"]}
    where = lambda role: "%s:%s" % (app, role)
    bg = colors[roles["background"]]

    lum = roles["background_luminance"].get(app, {})
    lb = luminance(bg)
    if "min" in lum and lb < lum["min"] or "max" in lum and lb > lum["max"]:
        errors.append({"code": "BACKGROUND_LUMINANCE", "where": where(roles["background"]),
                       "got": round(lb, 3), "want": lum})
    for role, need in roles["contrast_min"].items():
        c = contrast(colors[role], bg)
        if c < need:
            errors.append({"code": "ROLE_CONTRAST", "where": where(role), "got": round(c, 2), "min": need})
    order = [contrast(colors[r], bg) for r in roles["contrast_order"]]
    for i in range(len(order) - 1):
        if not order[i] > order[i + 1]:
            errors.append({"code": "ROLE_ORDER", "where": where(roles["contrast_order"][i + 1]),
                           "got": [round(v, 2) for v in order]})
    for role, (lo, hi) in roles["contrast_range"].items():
        c = contrast(colors[role], bg)
        if not lo <= c <= hi:
            errors.append({"code": "ROLE_RANGE", "where": where(role), "got": round(c, 2), "range": [lo, hi]})

    t = roles["template"]
    px = pixels(img, scale, scene["template"]["rect"], inset=0)
    far = max((dist(p, bg) for p in px), default=0)
    ink = [p for p in px if far > 0 and dist(p, bg) >= 0.9 * far]
    if len(ink) < t["min_ink_pixels"]:
        errors.append({"code": "TEMPLATE_MISSING", "where": where("template"), "got": len(ink)})
    else:
        inkc = mean(ink)
        c = contrast(inkc, bg)
        if c < t["contrast_min"]:
            errors.append({"code": "TEMPLATE_UNTINTED", "where": where("template"),
                           "why": "ink does not stand off the background", "got": round(c, 2)})
        d = dist(inkc, colors[t["tint_role"]])
        if d > t["tint_tolerance"]:
            errors.append({"code": "TEMPLATE_UNTINTED", "where": where("template"),
                           "why": "ink is not the %s role" % t["tint_role"], "got": round(d, 3)})
    return app, colors


def main(argv):
    if len(argv) < 3:
        print(__doc__, file=sys.stderr)
        return 2
    with open(argv[1]) as f:
        roles = json.load(f)
    errors, seen = [], {}
    for path in argv[2:]:
        r = grade_scene(roles, path, errors)
        if r:
            seen[r[0]] = r[1]
    if len(seen) >= 2:
        apps = sorted(seen)
        for role in roles["differ_between_appearances"]:
            a, b = seen[apps[0]][role], seen[apps[1]][role]
            if dist(a, b) < 0.1:
                errors.append({"code": "APPEARANCE_IGNORED", "where": role, "got": round(dist(a, b), 3)})
    print(json.dumps({"v": 0, "profile": roles["profile"], "ok": not errors,
                      "appearances": sorted(seen), "errors": errors}, sort_keys=True))
    return 0 if not errors else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
