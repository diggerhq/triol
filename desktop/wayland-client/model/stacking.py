"""Reference semantics of tirol-window-v1 (ticket X02).

    python3 -m model.stacking SCRIPT.json --out DIR   # DIR/<checkpoint>.ax.json

An executable statement of what protocol/tirol-window-v1.xml says about
stacking, activation, key/main windows, sheets, fullscreen and the menu bar.
It takes a window script (the same file the libwayland test client replays)
and yields, at each checkpoint, the E03 AX tree (qa/visual/axdiff shape) that
a correct compositor must produce. It never talks Wayland: it is the oracle,
not an implementation under test. Standard library only.

Window order is kept as one back-to-front list `z` of non-sheet windows; the
visible order is a stable sort of `z` by (level, fullscreen boost), so "front
of its level" is "move to the end of z". Sheets are not in `z`; each sits
immediately above its parent.
"""
from __future__ import annotations

import argparse
import json
import os
import sys

FORMAT = "tirol-window-script"
POLICIES = ("regular", "accessory", "prohibited")
FLAGS = ("cannot_become_key", "cannot_become_main", "hides_on_deactivate")
OPS = {
    "map": {"app", "win", "title", "frame"},
    "begin_sheet": {"app", "win", "title", "parent", "size"},
    "end_sheet": {"win"},
    "set_level": {"win", "level"},
    "set_flags": {"win", "flags"},
    "set_position": {"win", "x", "y"},
    "order": {"win", "mode"},
    "make_key": {"win"},
    "activate": {"app"},
    "set_policy": {"app", "policy"},
    "fullscreen": {"win", "on"},
    "unsupported": {"win", "request"},
    "checkpoint": {"name"},
}
OPTIONAL = {"map": {"level", "flags", "inset"}, "order": {"rel"}}


class ScriptError(ValueError):
    pass


def check_script(s) -> None:
    if not isinstance(s, dict) or s.get("format") != FORMAT or s.get("v") != 0:
        raise ScriptError(f"not a {FORMAT} v0 script")
    out = s.get("output", {})
    for k in ("w", "h", "menubar_h"):
        if not isinstance(out.get(k), int) or out[k] <= 0:
            raise ScriptError(f"output.{k} must be a positive int")
    apps = {}
    for a in s.get("apps", []):
        if a.get("policy", "regular") not in POLICIES:
            raise ScriptError(f"app {a.get('id')}: bad policy")
        if a.get("id") in apps:
            raise ScriptError(f"app {a['id']} twice")
        apps[a["id"]] = a
    wins, names = {}, set()
    for i, st in enumerate(s.get("steps", [])):
        op = st.get("op")
        if op not in OPS:
            raise ScriptError(f"step {i}: unknown op {op!r}")
        keys = set(st) - {"op"}
        if not OPS[op] <= keys or keys - OPS[op] - OPTIONAL.get(op, set()):
            raise ScriptError(f"step {i} {op}: keys {sorted(keys)}")
        if "app" in st and st["app"] not in apps:
            raise ScriptError(f"step {i}: unknown app {st['app']}")
        if op in ("map", "begin_sheet"):
            if st["win"] in wins:
                raise ScriptError(f"step {i}: window {st['win']} mapped twice")
            wins[st["win"]] = st["app"]
        elif op == "checkpoint":
            if st["name"] in names:
                raise ScriptError(f"step {i}: checkpoint {st['name']} twice")
            names.add(st["name"])
        elif "win" in st and st["win"] not in wins:
            raise ScriptError(f"step {i}: unknown window {st['win']}")
        for k in ("parent", "rel"):
            if st.get(k) is not None and st[k] not in wins:
                raise ScriptError(f"step {i}: unknown window {st[k]}")
        for f in st.get("flags", []):
            if f not in FLAGS:
                raise ScriptError(f"step {i}: unknown flag {f}")
        if op == "order" and st["mode"] not in ("above", "below", "out"):
            raise ScriptError(f"step {i}: bad order mode")
        if op == "set_policy" and st["policy"] not in POLICIES:
            raise ScriptError(f"step {i}: bad policy")


class Win:
    def __init__(self, name, app, title, frame, level=0, flags=(), inset=0):
        self.name, self.app, self.title = name, app, title
        self.frame = list(frame)
        self.level, self.flags, self.inset = level, set(flags), inset
        self.ordered_in = True
        self.hidden = False          # ordered out by hides_on_deactivate
        self.parent = None           # sheet parent name
        self.fullscreen = False
        self.saved = None


class World:
    def __init__(self, script, ignore_levels=False):
        check_script(script)
        self.out = script["output"]
        self.apps = {a["id"]: {"policy": a.get("policy", "regular"),
                               "menu": [m[0] for m in a.get("menu", [])],
                               "last_key": None, "main": None}
                     for a in script["apps"]}
        self.app_order = [a["id"] for a in script["apps"]]
        self.w: dict[str, Win] = {}
        self.z: list[str] = []       # non-sheet windows, back to front
        self.sheet_z: list[str] = []  # sheets, back to front
        self.active = None
        self.owner = None            # menu bar owner
        self.key = None
        self.ignore_levels = ignore_levels  # negative control only
        self.unsupported: list[str] = []

    def add_app(self, a, policy="regular", menu=()):
        """Stub compositor: apps appear as clients connect."""
        self.apps[a] = {"policy": policy, "menu": list(menu), "last_key": None, "main": None}
        self.app_order.append(a)

    # ---- order -----------------------------------------------------------
    def rank(self, n):
        w = self.w[n]
        if self.ignore_levels:
            return (0, 0)
        return (w.level, 1 if w.fullscreen and w.level <= 0 else 0)

    def visible(self, n):
        w = self.w[n]
        if w.parent is not None:
            return w.ordered_in and self.visible(w.parent)
        return w.ordered_in and not w.hidden

    def front_to_back(self):
        base = sorted((n for n in self.z if self.visible(n)),
                      key=lambda n: self.rank(n))   # stable: keeps z order
        res = []
        for n in reversed(base):
            res.extend(reversed(self.sheets_of(n)))
            res.append(n)
        return res

    def sheets_of(self, n):
        return [s for s in self.sheet_z if self.w[s].parent == n and self.w[s].ordered_in]

    def to_front(self, n):
        self.z.remove(n)
        self.z.append(n)

    def to_back(self, n):
        self.z.remove(n)
        self.z.insert(0, n)

    # ---- key / main ------------------------------------------------------
    def key_target(self, n):
        """The window that takes key when n is asked to: its topmost sheet."""
        sh = self.sheets_of(n)
        return sh[-1] if sh else n

    def can_key(self, n):
        w = self.w[n]
        return (self.visible(n) and "cannot_become_key" not in w.flags
                and self.apps[w.app]["policy"] != "prohibited"
                and not self.sheets_of(n))

    def set_key(self, n):
        self.key = n
        if n is None:
            return
        w = self.w[n]
        app = self.apps[w.app]
        app["last_key"] = n
        m = w.parent if w.parent is not None else n
        if "cannot_become_main" not in self.w[m].flags:
            app["main"] = m

    def pick_key(self, app):
        """Frontmost window of app that can be key (after a key loss)."""
        for n in self.front_to_back():
            if self.w[n].app == app and self.can_key(n):
                return n
        return None

    def refresh_key(self):
        if self.key is not None and not self.can_key(self.key):
            self.set_key(self.pick_key(self.active) if self.active else None)
        a = self.active
        if a and self.apps[a]["main"] and not self.visible(self.apps[a]["main"]):
            self.apps[a]["main"] = None

    # ---- ops -------------------------------------------------------------
    def step(self, st):
        getattr(self, "op_" + st["op"])(st)
        self.refresh_key()

    def op_map(self, st):
        w = Win(st["win"], st["app"], st["title"], st["frame"], st.get("level", 0),
                st.get("flags", []), st.get("inset", 0))
        self.w[w.name] = w
        self.z.append(w.name)
        if "hides_on_deactivate" in w.flags and self.active != w.app:
            w.hidden = True

    def op_begin_sheet(self, st):
        p = self.w[st["parent"]]
        if p.parent is not None or self.w.get(st["win"]) or p.app != st["app"]:
            raise ScriptError("bad_parent")
        sw, sh = st["size"]
        w = Win(st["win"], st["app"], st["title"],
                [p.frame[0] + (p.frame[2] - sw) // 2, p.frame[1] + p.inset, sw, sh], p.level)
        w.parent = p.name
        self.w[w.name] = w
        self.sheet_z.append(w.name)
        if self.active == w.app:
            self.set_key(w.name)
        elif self.apps[w.app]["last_key"] == p.name:
            self.apps[w.app]["last_key"] = w.name

    def op_end_sheet(self, st):
        w = self.w[st["win"]]
        parent = w.parent
        w.ordered_in = False
        self.sheet_z.remove(w.name)
        w.parent = None
        if self.key == w.name:
            self.set_key(self.key_target(parent) if self.can_key(self.key_target(parent)) else None)
        elif self.apps[w.app]["last_key"] == w.name:
            self.apps[w.app]["last_key"] = parent

    def op_set_level(self, st):
        w = self.w[st["win"]]
        if w.parent is not None:
            raise ScriptError("sheet_level")
        w.level = st["level"]
        self.to_front(w.name)
        for s in self.sheets_of(w.name):
            self.w[s].level = w.level

    def op_set_flags(self, st):
        self.w[st["win"]].flags = set(st["flags"])

    def move(self, n, x, y):
        w = self.w[n]
        dx, dy = x - w.frame[0], y - w.frame[1]
        w.frame[0], w.frame[1] = x, y
        for s in self.sheets_of(n):
            self.w[s].frame[0] += dx
            self.w[s].frame[1] += dy

    def op_set_position(self, st):
        if self.w[st["win"]].parent is None:
            self.move(st["win"], st["x"], st["y"])

    def op_order(self, st):
        n, mode, rel = st["win"], st["mode"], st.get("rel")
        w = self.w[n]
        if w.parent is not None:
            raise ScriptError("sheet_level")
        if mode == "out":
            w.ordered_in = False
            return
        w.ordered_in = True
        if rel is None:
            (self.to_front if mode == "above" else self.to_back)(n)
            return
        r = self.w[rel]
        if r.parent is not None:
            rel = r.parent
            r = self.w[rel]
        if self.rank(rel) == self.rank(n):
            self.z.remove(n)
            i = self.z.index(rel)
            self.z.insert(i + 1 if mode == "above" else i, n)
        elif self.rank(rel) > self.rank(n):
            self.to_front(n)
        else:
            self.to_back(n)

    def op_make_key(self, st):
        n = st["win"]
        w = self.w[n]
        top = w.parent or n
        w_top = self.w[top]
        w_top.ordered_in = True
        self.to_front(top)
        t = self.key_target(top)
        if self.active == w.app:
            if self.can_key(t):
                self.set_key(t)
        else:
            self.apps[w.app]["last_key"] = t

    def op_activate(self, st):
        a = st["app"]
        if self.apps[a]["policy"] == "prohibited" or self.active == a:
            return
        self.deactivate()
        self.active = a
        if self.apps[a]["policy"] == "regular":
            self.owner = a
        mine = [n for n in self.z if self.w[n].app == a]
        for n in mine:
            self.w[n].hidden = False
            self.to_front(n)
        lk = self.apps[a]["last_key"]
        if lk is not None and lk in self.w and self.w[lk].parent is None:
            lk = self.key_target(lk)
        self.set_key(lk if lk is not None and self.can_key(lk) else self.pick_key(a))

    def deactivate(self):
        if self.active is None:
            return
        for n in self.z:
            w = self.w[n]
            if w.app == self.active and "hides_on_deactivate" in w.flags:
                w.hidden = True
        self.active = None
        self.key = None

    def op_set_policy(self, st):
        a, p = st["app"], st["policy"]
        self.apps[a]["policy"] = p
        if p == "prohibited" and self.active == a:
            self.deactivate()
        if p == "regular" and self.active == a:
            self.owner = a

    def op_fullscreen(self, st):
        w = self.w[st["win"]]
        on = bool(st["on"])
        if on == w.fullscreen or w.parent is not None:
            return
        if on:
            w.saved = list(w.frame)
            self.move(w.name, 0, 0)
            w.frame[2], w.frame[3] = self.out["w"], self.out["h"]
        else:
            x, y, ww, hh = w.saved
            self.move(w.name, x, y)
            w.frame[2], w.frame[3] = ww, hh
        w.fullscreen = on
        self.to_front(w.name)

    def op_unsupported(self, st):
        self.unsupported.append(st["request"])

    def op_checkpoint(self, st):
        pass

    # ---- observation -----------------------------------------------------
    def menubar_visible(self):
        k = self.key
        if k is None:
            return True
        top = self.w[k].parent or k
        return not self.w[top].fullscreen

    def ax(self):
        """E03 AX tree: the screen, the menu bar, then windows front to back."""
        kids = []
        owner = self.owner
        kids.append({"role": "menubar", "id": "menubar",
                     "attrs": {"owner": owner, "visible": self.menubar_visible()},
                     "children": [{"role": "menubaritem", "title": t}
                                  for t in (self.apps[owner]["menu"] if owner else [])]})
        for n in self.front_to_back():
            w = self.w[n]
            attrs = {"app": w.app, "level": w.level,
                     "main": self.apps[w.app]["main"] == n and self.active == w.app,
                     "fullscreen": w.fullscreen}
            if w.parent is not None:
                attrs["sheet_of"] = w.parent
            kids.append({"role": "window", "id": n, "title": w.title,
                         "frame": list(w.frame), "focused": self.key == n, "attrs": attrs})
        return {"role": "screen", "id": "main",
                "frame": [0, 0, self.out["w"], self.out["h"]],
                "attrs": {"active": self.active}, "children": kids}


def run(script, ignore_levels=False):
    """{checkpoint name: AX tree}; also the unsupported requests, in order."""
    world = World(script, ignore_levels)
    caps = {}
    for st in script["steps"]:
        world.step(st)
        if st["op"] == "checkpoint":
            caps[st["name"]] = json.loads(json.dumps(world.ax()))
    return caps, world.unsupported


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(prog="model.stacking")
    ap.add_argument("script")
    ap.add_argument("--out", required=True)
    ap.add_argument("--ignore-levels", action="store_true",
                    help="negative control: order by recency only")
    a = ap.parse_args(argv)
    with open(a.script) as f:
        script = json.load(f)
    try:
        caps, _ = run(script, a.ignore_levels)
    except ScriptError as e:
        print(f"ERROR {e}", file=sys.stderr)
        return 2
    os.makedirs(a.out, exist_ok=True)
    for name, tree in caps.items():
        with open(os.path.join(a.out, name + ".ax.json"), "w") as f:
            json.dump(tree, f, indent=1, sort_keys=True)
            f.write("\n")
    print(f"OK {len(caps)} checkpoint(s)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
