"""Accessibility-tree differ.

    python3 -m qa.visual.axdiff EXPECTED.json ACTUAL.json [--frame-tol N] [--out DIFF.json]

A tree node is {"role", "id"?, "title"?, "value"?, "frame"?: [x,y,w,h],
"enabled"?, "focused"?, "children"?: [...]}. Both the Mac capture and the Tirol
guest runner emit this shape (README.md). Children match by `id` when both
have one, else by (role, title) in order. Each difference names the node path,
e.g. `window[main]/button[ok]`, and the compare region the path maps to when a
regions spec is given (`role:id`, the names demo.py and captures use).

Exit 0 same, 1 different, 2 input error.
"""
from __future__ import annotations

import argparse
import json
import sys

ATTRS = ("title", "value", "enabled", "focused")
NODE_KEYS = {"role", "id", "title", "value", "frame", "enabled", "focused", "children", "attrs"}

def _load(path):
    with open(path) as f:
        return json.load(f)



class TreeError(ValueError):
    pass


def check_tree(node, path="$") -> None:
    if not isinstance(node, dict) or not isinstance(node.get("role"), str):
        raise TreeError(f"{path}: node needs a string role")
    extra = set(node) - NODE_KEYS
    if extra:
        raise TreeError(f"{path}: unknown keys {sorted(extra)}")
    fr = node.get("frame")
    if fr is not None and not (isinstance(fr, list) and len(fr) == 4 and all(isinstance(v, (int, float)) for v in fr)):
        raise TreeError(f"{path}: frame must be [x, y, w, h]")
    for i, c in enumerate(node.get("children", [])):
        check_tree(c, f"{path}.children[{i}]")


def label(node) -> str:
    key = node.get("id") or node.get("title") or ""
    return f"{node['role']}[{key}]"


def _match(exp_kids, act_kids):
    """Pairs (e, a) with None for unmatched, in expected order then extras."""
    used = set()
    pairs = []
    for e in exp_kids:
        hit = None
        for j, a in enumerate(act_kids):
            if j in used:
                continue
            if e.get("id") is not None and a.get("id") is not None:
                ok = e["id"] == a["id"] and e["role"] == a["role"]
            else:
                ok = e["role"] == a["role"] and e.get("title") == a.get("title")
            if ok:
                hit = j
                break
        if hit is None:
            pairs.append((e, None))
        else:
            used.add(hit)
            pairs.append((e, act_kids[hit]))
    pairs += [(None, a) for j, a in enumerate(act_kids) if j not in used]
    return pairs


def diff(expected, actual, frame_tol: float = 1.0) -> list[dict]:
    check_tree(expected)
    check_tree(actual)
    out: list[dict] = []

    def walk(e, a, path):
        if e["role"] != a["role"]:
            out.append({"kind": "role", "path": path, "expected": e["role"], "actual": a["role"]})
            return
        for k in ATTRS:
            if e.get(k) != a.get(k):
                out.append({"kind": "attr", "path": path, "attr": k, "expected": e.get(k), "actual": a.get(k)})
        if e.get("attrs") != a.get("attrs"):
            out.append({"kind": "attr", "path": path, "attr": "attrs", "expected": e.get("attrs"), "actual": a.get("attrs")})
        fe, fa = e.get("frame"), a.get("frame")
        if (fe is None) != (fa is None) or (fe and max(abs(x - y) for x, y in zip(fe, fa)) > frame_tol):
            out.append({"kind": "frame", "path": path, "expected": fe, "actual": fa})
        order_e = [label(c) for c in e.get("children", [])]
        for ce, ca in _match(e.get("children", []), a.get("children", [])):
            if ca is None:
                out.append({"kind": "missing", "path": f"{path}/{label(ce)}", "node": label(ce),
                            "region": f"{ce['role']}:{ce['id']}" if ce.get("id") else None})
            elif ce is None:
                out.append({"kind": "extra", "path": f"{path}/{label(ca)}", "node": label(ca)})
            else:
                walk(ce, ca, f"{path}/{label(ce)}")
        order_a = [label(c) for c in a.get("children", []) if label(c) in order_e]
        if [x for x in order_e if x in order_a] != order_a:
            out.append({"kind": "order", "path": path, "expected": order_e, "actual": order_a})

    walk(expected, actual, label(expected))
    return out


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(prog="python3 -m qa.visual.axdiff")
    ap.add_argument("expected")
    ap.add_argument("actual")
    ap.add_argument("--frame-tol", type=float, default=1.0)
    ap.add_argument("--out")
    a = ap.parse_args(argv)
    try:
        d = diff(_load(a.expected), _load(a.actual), a.frame_tol)
    except (OSError, ValueError) as e:
        print(f"error: {e}", file=sys.stderr)
        return 2
    if a.out:
        with open(a.out, "w") as f:
            json.dump({"v": 0, "status": "fail" if d else "pass", "diffs": d}, f, indent=1)
            f.write("\n")
    for x in d:
        print(f"{x['kind'].upper()} {x['path']}" + (f" {x.get('attr')}: {x['expected']!r} != {x['actual']!r}" if x["kind"] == "attr" else ""))
    print("PASS" if not d else f"FAIL {len(d)} difference(s)")
    return 1 if d else 0


if __name__ == "__main__":
    sys.exit(main())
