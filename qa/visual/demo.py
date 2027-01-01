"""An original demo window used as test material for E03.

`build(state)` turns a small UI state into three things that must agree:
draw ops for raster.render, an accessibility tree for axdiff, and the named
regions spec for compare. Perturbations for the negative controls are part of
the state, so a control is produced by the same code path as the reference:

  state["omit"]    set of control ids not drawn and not in the AX tree
  state["offset"]  {control id: [dx, dy]} moves one control's pixels and frame
  state["label"]   {control id: text} replaces a control's visible text
"""
from __future__ import annotations

from .raster import text_width

W, H = 240, 150
INK = [40, 44, 52]
BLUE = [46, 104, 196]


def initial_state() -> dict:
    return {"text": "", "checked": False, "clicked": False, "progress": 0.4, "focus": None,
            "omit": set(), "offset": {}, "label": {}}


def _controls(st):
    """(id, role, title, frame[x,y,w,h], text-kind?) in drawing order."""
    return [
        ("close", "button", "CLOSE", [221, 4, 12, 12]),
        ("name.label", "statictext", "NAME", [10, 32, 0, 7]),
        ("name.field", "textfield", "NAME", [50, 27, 120, 17]),
        ("save", "checkbox", "SAVE", [10, 56, 40, 10]),
        ("lamp", "image", "STATUS LAMP", [193, 55, 14, 14]),
        ("progress", "progressindicator", "PROGRESS", [10, 80, 160, 8]),
        ("more", "disclosure", "MORE", [178, 80, 40, 9]),
        ("status", "statictext", "STATUS", [10, 117, 0, 7]),
        ("ok", "button", "OK", [120, 110, 50, 20]),
        ("cancel", "button", "CANCEL", [180, 110, 52, 20]),
    ]


def _text(ops, x, y, size, text, color):
    ops.append({"op": "text", "x": x, "y": y, "size": size, "text": text, "color": color})


def build(state: dict) -> dict:
    st = dict(initial_state())
    st.update(state)
    ops = [
        {"op": "hgrad", "x": 0, "y": 0, "w": W, "h": 20, "from": [52, 84, 140], "to": [96, 150, 200]},
    ]
    _text(ops, 8, 7, 7, "TIROL DEMO", [255, 255, 255])
    ax_children, regions = [], [
        {"name": "titlebar", "rect": [0, 0, W, 20], "kind": "default"},
        {"name": "text:title", "rect": [7, 6, int(text_width("TIROL DEMO", 7)) + 3, 10], "kind": "text"},
    ]
    for cid, role, title, frame in _controls(st):
        label = st["label"].get(cid)
        dx, dy = st["offset"].get(cid, (0, 0))
        x, y, fw, fh = frame[0] + dx, frame[1] + dy, frame[2], frame[3]
        rx, ry = frame[0], frame[1]  # regions come from the reference layout
        ax = {"role": role, "id": cid, "title": title, "frame": [x, y, fw, fh], "enabled": True}
        texts = []  # (region name, x, y, size, text, color)
        if cid == "close":
            body = [{"op": "rect", "x": x, "y": y, "w": fw, "h": fh, "color": [225, 230, 238]},
                    {"op": "line", "pts": [[x + 3, y + 3], [x + 9, y + 9]], "width": 1.5, "color": INK},
                    {"op": "line", "pts": [[x + 9, y + 3], [x + 3, y + 9]], "width": 1.5, "color": INK}]
            kind = "default"
        elif cid == "name.label":
            t = label or "NAME"
            fw = int(text_width(t, 7)) + 1
            ax["frame"][2] = fw
            body, kind = [], None
            texts.append(("text:name.label", x, y, 7, t, INK))
            ax["title"] = t
        elif cid == "name.field":
            border = BLUE if st["focus"] == "name.field" else [120, 120, 130]
            body = [{"op": "rect", "x": x, "y": y, "w": fw, "h": fh, "color": border},
                    {"op": "rect", "x": x + 1, "y": y + 1, "w": fw - 2, "h": fh - 2, "color": [255, 255, 255]}]
            kind = "default"
            ax["value"] = st["text"]
            ax["focused"] = st["focus"] == "name.field"
            if st["text"]:
                texts.append(("text:name.value", x + 5, y + 5, 7, label or st["text"], INK))
        elif cid == "save":
            body = [{"op": "rect", "x": x, "y": y, "w": 10, "h": 10, "color": [110, 110, 120]},
                    {"op": "rect", "x": x + 1, "y": y + 1, "w": 8, "h": 8, "color": [255, 255, 255]}]
            if st["checked"]:
                body.append({"op": "line", "pts": [[x + 2, y + 5], [x + 4, y + 8], [x + 8, y + 2]],
                             "width": 1.6, "color": BLUE})
            texts.append(("text:save", x + 16, y + 2, 7, label or "SAVE", INK))
            ax["value"] = 1 if st["checked"] else 0
            kind = "default"
        elif cid == "lamp":
            body = [{"op": "ellipse", "cx": x + 7, "cy": y + 7, "rx": 6.5, "ry": 6.5,
                     "color": [60, 170, 90] if st["clicked"] else [170, 170, 176]}]
            kind = "default"
        elif cid == "progress":
            body = [{"op": "rrect", "x": x, "y": y, "w": fw, "h": fh, "r": 4, "color": [210, 212, 220]},
                    {"op": "rrect", "x": x, "y": y, "w": max(8, fw * st["progress"]), "h": fh, "r": 4, "color": BLUE}]
            ax["value"] = st["progress"]
            kind = "default"
        elif cid == "more":
            body = [{"op": "poly", "pts": [[x, y + 1], [x + 8, y + 1], [x + 4, y + 7]], "color": INK}]
            texts.append(("text:more", x + 12, y + 1, 7, label or "MORE", INK))
            kind = "default"
        elif cid == "status":
            t = label or ("CLICKED" if st["clicked"] else "READY")
            fw = int(text_width(t, 7)) + 1
            ax["frame"][2] = fw
            ax["value"] = t
            body, kind = [], None
            texts.append(("text:status", x, y, 7, t, INK))
        else:  # ok, cancel
            primary = cid == "ok"
            body = [{"op": "rrect", "x": x, "y": y, "w": fw, "h": fh, "r": 5,
                     "color": BLUE if primary else [224, 226, 232]}]
            t = label or title
            tw = text_width(t, 7)
            texts.append((f"text:{cid}", x + (fw - tw) / 2, y + 6.5, 7, t,
                          [255, 255, 255] if primary else INK))
            kind = "default"
        if cid not in st["omit"]:
            ops += body
            for _, tx, ty, size, t, col in texts:
                _text(ops, tx, ty, size, t, col)
            ax_children.append(ax)
        if kind:
            regions.append({"name": f"{role}:{cid}", "rect": [rx - 1, ry - 1, frame[2] + 2, frame[3] + 2], "kind": kind})
        for rname, tx, ty, size, t, _ in texts:
            if cid in ("name.label", "status"):
                continue  # the control's own region below is the text region
            if cid in ("ok", "cancel"):
                t0 = title
                tx = rx + (frame[2] - text_width(t0, 7)) / 2
            else:
                t0 = t
                tx, ty = tx - dx, ty - dy
            regions.append({"name": rname, "rect": [int(tx) - 1, int(ty) - 1, int(text_width(t0, size)) + 3, size + 3],
                            "kind": "text"})
        if cid in ("name.label", "status"):
            regions.append({"name": f"{role}:{cid}", "rect": [rx - 1, ry - 1, fw + 2, frame[3] + 2], "kind": "text"})
    scene = {"w": W, "h": H, "bg": [236, 238, 242], "ops": ops}
    ax = {"role": "window", "id": "main", "title": "TIROL DEMO", "frame": [0, 0, W, H], "children": ax_children}
    return {"scene": scene, "ax": ax, "regions": {"v": 0, "regions": regions}}
