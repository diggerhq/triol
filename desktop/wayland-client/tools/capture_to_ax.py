"""Turn tests/probe output into E03 AX trees (one file per checkpoint).

    python3 tools/capture_to_ax.py SCRIPT.json PROBE.out --out DIR

Everything in the tree comes from what the client observed over the wire
(window list order/layer/frame, per-window state events, activation and
menu_bar events); from the script only the app menus (the client's own
input) and the output size are taken. T0 lines are collected separately.
"""
import argparse
import json
import os
import sys


def parse(script, text):
    menus = {a["id"]: [t for t, _ in a.get("menu", [])] for a in script["apps"]}
    out = script["output"]
    caps, t0, cur = {}, [], None
    for ln in text.splitlines():
        f = ln.split(" ")
        if ln.startswith("T0 "):
            t0.append(ln)
        elif f[0] == "CHECKPOINT":
            cur = {"name": f[1], "wins": []}
        elif f[0] == "ACTIVE":
            cur["active"] = None if f[1] == "-" else f[1]
        elif f[0] == "MENUBAR":
            cur["owner"] = None if f[1] == "-" else f[1]
            cur["visible"] = f[2] == "1"
        elif f[0] == "WIN":
            name, _num, layer, x, y, w, h, key, main, fs, sheet = f[1:12]
            title = " ".join(f[12:])
            cur["wins"].append((name, title, [int(x), int(y), int(w), int(h)], key == "1",
                                int(layer), main == "1", fs == "1", None if sheet == "-" else sheet))
        elif f[0] == "END":
            caps[cur["name"]] = cur
            cur = None
        elif ln.strip():
            raise SystemExit(f"capture_to_ax: unexpected line {ln!r}")
    if cur is not None:
        raise SystemExit("capture_to_ax: truncated capture (no END)")
    trees = {}
    for name, c in caps.items():
        kids = [{"role": "menubar", "id": "menubar",
                 "attrs": {"owner": c["owner"], "visible": c["visible"]},
                 "children": [{"role": "menubaritem", "title": t}
                              for t in (menus.get(c["owner"], []) if c["owner"] else [])]}]
        for (n, title, frame, key, layer, main, fs, sheet) in c["wins"]:
            kids.append({"role": "window", "id": n, "title": title, "frame": frame, "focused": key,
                         "attrs": dict({"app": None, "level": layer, "main": main, "fullscreen": fs},
                                       **({"sheet_of": sheet} if sheet else {}))})
        trees[name] = {"role": "screen", "id": "main", "frame": [0, 0, out["w"], out["h"]],
                       "attrs": {"active": c["active"]}, "children": kids}
    return trees, t0


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("script")
    ap.add_argument("probe_out")
    ap.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    with open(a.script) as f:
        script = json.load(f)
    with open(a.probe_out) as f:
        text = f.read()
    # window -> app: the probe knows which connection created each window
    apps = {}
    for st in script["steps"]:
        if st["op"] in ("map", "begin_sheet"):
            apps[st["win"]] = st["app"]
    trees, t0 = parse(script, text)
    for t in trees.values():
        for k in t["children"][1:]:
            k["attrs"]["app"] = apps[k["id"]]
    os.makedirs(a.out, exist_ok=True)
    for name, tree in trees.items():
        with open(os.path.join(a.out, name + ".ax.json"), "w") as f:
            json.dump(tree, f, indent=1, sort_keys=True)
            f.write("\n")
    with open(os.path.join(a.out, "t0.txt"), "w") as f:
        f.write("".join(l + "\n" for l in t0))
    print(f"OK {len(trees)} checkpoint(s), {len(t0)} T0 line(s)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
