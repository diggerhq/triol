"""Stacking/activation check on E03 AX trees from a tirol-window capture.

    python3 tools/check_stacking.py EXPECT.json CAPTURE_DIR

Two independent layers, neither uses model/stacking.py:
  invariants  - every checkpoint: levels non-increasing front to back, each
                sheet directly in front of its parent at the parent's level,
                at most one focused window and it belongs to the active app,
                menu bar items only when there is an owner
  expect      - hand-written per-checkpoint facts (vectors/*.expect.json)
Prints one line per failure and STACKING PASS/FAIL. Exit 0 pass, 1 fail.
"""
import json
import os
import sys


def windows(tree):
    return [c for c in tree["children"] if c["role"] == "window"]


def invariants(name, tree):
    errs = []
    ws = windows(tree)
    by = {w["id"]: i for i, w in enumerate(ws)}
    prev = None
    for w in ws:
        lvl = w["attrs"]["level"]
        if "sheet_of" in w["attrs"]:
            p = w["attrs"]["sheet_of"]
            if by.get(p) != by[w["id"]] + 1:
                errs.append(f"{name}: sheet {w['id']} not directly in front of {p}")
            elif ws[by[p]]["attrs"]["level"] != lvl:
                errs.append(f"{name}: sheet {w['id']} level {lvl} != parent level")
        if prev is not None and lvl > prev[1]:
            errs.append(f"{name}: {w['id']} (level {lvl}) below {prev[0]} (level {prev[1]})")
        prev = (w["id"], lvl)
    foc = [w for w in ws if w.get("focused")]
    if len(foc) > 1:
        errs.append(f"{name}: {len(foc)} focused windows")
    active = tree["attrs"]["active"]
    for w in foc:
        if w["attrs"]["app"] != active:
            errs.append(f"{name}: focused {w['id']} not in active app {active}")
    mb = tree["children"][0]
    if mb["attrs"]["owner"] is None and mb.get("children"):
        errs.append(f"{name}: menu items without an owner")
    return errs


def expect(name, tree, e):
    errs = []
    ws = windows(tree)
    ids = [w["id"] for w in ws]
    focused = next((w["id"] for w in ws if w.get("focused")), None)
    main = next((w["id"] for w in ws if w["attrs"]["main"]), None)
    mb = tree["children"][0]["attrs"]
    if "front_to_back" in e and ids != e["front_to_back"]:
        errs.append(f"{name}: order {ids}, expected {e['front_to_back']}")
    if "front" in e and (not ids or ids[0] != e["front"]):
        errs.append(f"{name}: front {ids[:1]}, expected {e['front']}")
    for a in e.get("absent", []):
        if a in ids:
            errs.append(f"{name}: {a} on screen, expected hidden")
    if "key" in e and focused != e["key"]:
        errs.append(f"{name}: key {focused}, expected {e['key']}")
    if "main" in e and main != e["main"]:
        errs.append(f"{name}: main {main}, expected {e['main']}")
    if "active" in e and tree["attrs"]["active"] != e["active"]:
        errs.append(f"{name}: active {tree['attrs']['active']}, expected {e['active']}")
    if "menubar_owner" in e and mb["owner"] != e["menubar_owner"]:
        errs.append(f"{name}: menu bar owner {mb['owner']}, expected {e['menubar_owner']}")
    if "menubar_visible" in e and mb["visible"] != e["menubar_visible"]:
        errs.append(f"{name}: menu bar visible {mb['visible']}, expected {e['menubar_visible']}")
    for w, fr in e.get("frame", {}).items():
        got = next((x["frame"] for x in ws if x["id"] == w), None)
        if got != fr:
            errs.append(f"{name}: {w} frame {got}, expected {fr}")
    for s, p in e.get("sheet_of", {}).items():
        got = next((x["attrs"].get("sheet_of") for x in ws if x["id"] == s), None)
        if got != p:
            errs.append(f"{name}: {s} sheet_of {got}, expected {p}")
    return errs


def main(argv=None):
    argv = argv or sys.argv[1:]
    with open(argv[0]) as f:
        ex = json.load(f)
    errs = []
    for name, e in ex["checkpoints"].items():
        p = os.path.join(argv[1], name + ".ax.json")
        if not os.path.exists(p):
            errs.append(f"{name}: no capture")
            continue
        with open(p) as f:
            tree = json.load(f)
        errs += invariants(name, tree) + expect(name, tree, e)
    for x in errs:
        print("FAIL", x)
    print("STACKING FAIL" if errs else f"STACKING PASS ({len(ex['checkpoints'])} checkpoints)")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
