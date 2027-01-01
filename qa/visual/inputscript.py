"""Portable input scripts (format `tirol-input`, v0) and the replay engine.

One script drives both the Mac capture runner and the Tirol guest runner. Each
side implements `Backend`; `replay` walks the steps, waits only on
accessibility conditions (never on wall-clock sleeps), and writes a run
directory that `grade` compares side by side. README.md has the full format.

    python3 -m qa.visual.inputscript check SCRIPT.json
    python3 -m qa.visual.inputscript replay SCRIPT.json --fake-demo --out RUN_DIR [--aa grid4]
    python3 -m qa.visual.inputscript grade EXPECTED_RUN ACTUAL_RUN [--regions SPEC.json]
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import sys

from . import png

FORMAT, VERSION = "tirol-input", 0
KEYS = ({chr(c) for c in range(ord("a"), ord("z") + 1)} | {str(d) for d in range(10)}
        | {"Return", "Tab", "Escape", "Space", "Backspace", "Delete", "Left", "Right", "Up", "Down",
           "Home", "End", "PageUp", "PageDown"} | {f"F{n}" for n in range(1, 13)})
MODS = ("shift", "ctrl", "alt", "cmd")
BUTTONS = ("left", "right", "middle")
POINTER_ACTIONS = ("move", "down", "up", "click")
MAX_TIMEOUT_MS = 60_000
_SEG = re.compile(r"^(\*\*|\*|[a-z][a-z0-9]*)(?:\[([^\[\]/]+)\])?$")

def _load(path):
    with open(path) as f:
        return json.load(f)



class ScriptError(ValueError):
    pass


# ---------------------------------------------------------------- validation

def _num(v, what, lo=None, hi=None):
    if isinstance(v, bool) or not isinstance(v, (int, float)):
        raise ScriptError(f"{what} must be a number")
    if (lo is not None and v < lo) or (hi is not None and v > hi):
        raise ScriptError(f"{what} out of range")


def parse_selector(sel: str) -> list[tuple[str, str | None]]:
    if not isinstance(sel, str) or not sel:
        raise ScriptError("selector must be a non-empty string")
    segs = []
    for part in sel.split("/"):
        m = _SEG.match(part)
        if not m:
            raise ScriptError(f"bad selector segment {part!r} in {sel!r}")
        if m.group(1) == "**" and m.group(2):
            raise ScriptError("'**' takes no key")
        segs.append((m.group(1), m.group(2)))
    return segs


def check_cond(c, where="until"):
    if not isinstance(c, dict) or len(c) == 0:
        raise ScriptError(f"{where}: condition must be an object")
    if "all" in c or "any" in c:
        k = "all" if "all" in c else "any"
        if set(c) != {k} or not isinstance(c[k], list) or not c[k]:
            raise ScriptError(f"{where}: {k} takes a non-empty list only")
        for i, s in enumerate(c[k]):
            check_cond(s, f"{where}.{k}[{i}]")
    elif "not" in c:
        if set(c) != {"not"}:
            raise ScriptError(f"{where}: not takes one condition")
        check_cond(c["not"], f"{where}.not")
    elif "exists" in c or "absent" in c or "focused" in c:
        k = next(k for k in ("exists", "absent", "focused") if k in c)
        if set(c) != {k}:
            raise ScriptError(f"{where}: unexpected keys with {k}")
        parse_selector(c[k])
    elif "attr" in c:
        if set(c) != {"attr", "name", "equals"} or c["name"] not in ("title", "value", "enabled", "focused"):
            raise ScriptError(f"{where}: attr needs name (title|value|enabled|focused) and equals")
        parse_selector(c["attr"])
    else:
        raise ScriptError(f"{where}: unknown condition {sorted(c)}")


def check(script) -> dict:
    if not isinstance(script, dict):
        raise ScriptError("script must be an object")
    if script.get("format") != FORMAT or script.get("v") != VERSION:
        raise ScriptError(f"format must be {FORMAT!r} v{VERSION}")
    extra = set(script) - {"format", "v", "name", "viewport", "steps", "note"}
    if extra:
        raise ScriptError(f"unknown keys {sorted(extra)}")
    vp = script.get("viewport")
    if not isinstance(vp, dict) or set(vp) - {"w", "h", "scale"}:
        raise ScriptError("viewport must be {w, h, scale}")
    _num(vp.get("w"), "viewport.w", 1, 16384)
    _num(vp.get("h"), "viewport.h", 1, 16384)
    _num(vp.get("scale", 1), "viewport.scale", 1, 4)
    steps = script.get("steps")
    if not isinstance(steps, list) or not steps:
        raise ScriptError("steps must be a non-empty list")
    names = set()
    for i, s in enumerate(steps):
        w = f"steps[{i}]"
        if not isinstance(s, dict):
            raise ScriptError(f"{w}: step must be an object")
        op = s.get("op")
        allowed = {"key": {"key", "mods"}, "text": {"text"},
                   "pointer": {"action", "x", "y", "button", "count"},
                   "scroll": {"x", "y", "dx", "dy", "unit"},
                   "wait": {"until", "timeout_ms"}, "capture": {"name"}}.get(op)
        if allowed is None:
            raise ScriptError(f"{w}: unknown op {op!r}")
        extra = set(s) - allowed - {"op", "note"}
        if extra:
            raise ScriptError(f"{w}: unknown keys {sorted(extra)}")
        if op == "key":
            if s.get("key") not in KEYS:
                raise ScriptError(f"{w}: unknown key {s.get('key')!r}")
            mods = s.get("mods", [])
            if not isinstance(mods, list) or any(m not in MODS for m in mods) or len(set(mods)) != len(mods):
                raise ScriptError(f"{w}: mods must be distinct names from {MODS}")
        elif op == "text":
            t = s.get("text")
            if not isinstance(t, str) or not t or any(ord(ch) < 32 or ord(ch) == 127 for ch in t):
                raise ScriptError(f"{w}: text must be non-empty printable text (use key for Return, Tab)")
        elif op in ("pointer", "scroll"):
            _num(s.get("x"), f"{w}.x", 0, vp["w"])
            _num(s.get("y"), f"{w}.y", 0, vp["h"])
            if op == "pointer":
                if s.get("action") not in POINTER_ACTIONS:
                    raise ScriptError(f"{w}: action must be one of {POINTER_ACTIONS}")
                if s.get("button", "left") not in BUTTONS:
                    raise ScriptError(f"{w}: button must be one of {BUTTONS}")
                c = s.get("count", 1)
                if not isinstance(c, int) or isinstance(c, bool) or not 1 <= c <= 3:
                    raise ScriptError(f"{w}: count must be 1..3")
            else:
                _num(s.get("dx", 0), f"{w}.dx", -1000, 1000)
                _num(s.get("dy", 0), f"{w}.dy", -1000, 1000)
                if s.get("unit", "line") not in ("line", "pixel"):
                    raise ScriptError(f"{w}: unit must be line or pixel")
        elif op == "wait":
            check_cond(s.get("until"), f"{w}.until")
            t = s.get("timeout_ms")
            if not isinstance(t, int) or isinstance(t, bool) or not 0 <= t <= MAX_TIMEOUT_MS:
                raise ScriptError(f"{w}: timeout_ms must be an integer 0..{MAX_TIMEOUT_MS}")
        elif op == "capture":
            n = s.get("name")
            if not isinstance(n, str) or not re.fullmatch(r"[a-z0-9][a-z0-9_-]{0,47}", n) or n in names:
                raise ScriptError(f"{w}: capture name must be unique [a-z0-9_-]")
            names.add(n)
    return script


def canonical(script) -> bytes:
    return json.dumps(check(script), sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def script_sha256(script) -> str:
    return hashlib.sha256(canonical(script)).hexdigest()


# ------------------------------------------------------------- AX conditions

def _seg_match(node, role, key):
    if role not in ("*", node.get("role")):
        return False
    return key is None or key in (node.get("id"), node.get("title"))


def select(tree, sel: str) -> list[dict]:
    segs = parse_selector(sel)

    def go(nodes, i):
        if i == len(segs):
            return nodes
        role, key = segs[i]
        out = []
        for n in nodes:
            if role == "**":
                stack = [n]
                while stack:  # zero or more levels down
                    m = stack.pop()
                    out += go([m], i + 1)
                    stack += m.get("children", [])
            elif _seg_match(n, role, key):
                out += go(n.get("children", []), i + 1) if i + 1 < len(segs) else [n]
        return out

    # the first segment matches the root itself
    if segs[0][0] == "**":
        return go([tree], 0)
    if not _seg_match(tree, *segs[0]):
        return []
    return [tree] if len(segs) == 1 else go(tree.get("children", []), 1)


def holds(tree, c) -> bool:
    if "all" in c:
        return all(holds(tree, s) for s in c["all"])
    if "any" in c:
        return any(holds(tree, s) for s in c["any"])
    if "not" in c:
        return not holds(tree, c["not"])
    if "exists" in c:
        return bool(select(tree, c["exists"]))
    if "absent" in c:
        return not select(tree, c["absent"])
    if "focused" in c:
        return any(n.get("focused") is True for n in select(tree, c["focused"]))
    return any(n.get(c["name"]) == c["equals"] for n in select(tree, c["attr"]))


# ----------------------------------------------------------------- replaying

class Backend:
    """What a runner implements. Coordinates are viewport points."""

    def key(self, key: str, mods: list[str]) -> None: raise NotImplementedError
    def text(self, text: str) -> None: raise NotImplementedError
    def pointer(self, action: str, x: float, y: float, button: str, count: int) -> None: raise NotImplementedError
    def scroll(self, x: float, y: float, dx: float, dy: float, unit: str) -> None: raise NotImplementedError
    def ax(self) -> dict: raise NotImplementedError
    def capture(self) -> png.Image: raise NotImplementedError
    def now_ms(self) -> int: raise NotImplementedError
    def sleep_ms(self, ms: int) -> None: raise NotImplementedError

    def describe(self) -> dict:
        return {"backend": type(self).__name__}


def replay(script, backend: Backend, out_dir: str, poll_ms: int = 20) -> dict:
    check(script)
    if os.path.exists(out_dir) and os.listdir(out_dir):
        raise ScriptError(f"refusing to reuse non-empty run directory {out_dir}")
    os.makedirs(os.path.join(out_dir, "captures"), exist_ok=True)
    t0 = backend.now_ms()
    steps, status = [], "pass"
    for i, s in enumerate(script["steps"]):
        op = s["op"]
        rec = {"i": i, "op": op, "t_ms": backend.now_ms() - t0}
        try:
            if op == "key":
                backend.key(s["key"], list(s.get("mods", [])))
            elif op == "text":
                backend.text(s["text"])
            elif op == "pointer":
                backend.pointer(s["action"], s["x"], s["y"], s.get("button", "left"), s.get("count", 1))
            elif op == "scroll":
                backend.scroll(s["x"], s["y"], s.get("dx", 0), s.get("dy", 0), s.get("unit", "line"))
            elif op == "wait":
                start = backend.now_ms()
                while not holds(backend.ax(), s["until"]):
                    if backend.now_ms() - start >= s["timeout_ms"]:
                        rec["status"] = "timeout"
                        break
                    backend.sleep_ms(poll_ms)
                rec["waited_ms"] = backend.now_ms() - start
            elif op == "capture":
                img, tree = backend.capture(), backend.ax()
                base = os.path.join(out_dir, "captures", s["name"])
                png.write(base + ".png", img)
                with open(base + ".ax.json", "w") as f:
                    json.dump(tree, f, indent=1, sort_keys=True)
                    f.write("\n")
                rec["name"] = s["name"]
                rec["png_sha256"] = hashlib.sha256(png.encode(img)).hexdigest()
            rec.setdefault("status", "ok")
        except Exception as e:  # a runner fault is recorded, never hidden
            rec["status"], rec["error"] = "error", f"{type(e).__name__}: {e}"
        steps.append(rec)
        if rec["status"] != "ok":
            status = "fail" if rec["status"] == "timeout" else "error"
            break
    transcript = {"v": VERSION, "format": FORMAT + "-run", "script_sha256": script_sha256(script),
                  "script_name": script.get("name"), "runner": backend.describe(), "status": status,
                  "steps": steps}
    with open(os.path.join(out_dir, "transcript.json"), "w") as f:
        json.dump(transcript, f, indent=1, sort_keys=True)
        f.write("\n")
    return transcript


def grade(expected_dir: str, actual_dir: str, regions=None, frame_tol: float = 1.0) -> dict:
    """Compare two runs of one script: step outcomes, every capture's pixels and AX tree.

    `regions` is one compare spec for every capture, or {"captures": {name: spec}}.
    """
    from . import axdiff, compare
    te = _load(os.path.join(expected_dir, "transcript.json"))
    ta = _load(os.path.join(actual_dir, "transcript.json"))
    problems, caps = [], []
    if te["script_sha256"] != ta["script_sha256"]:
        problems.append({"kind": "script_mismatch"})
    for run, t in (("expected", te), ("actual", ta)):
        if t["status"] != "pass":
            bad = t["steps"][-1]
            problems.append({"kind": "run_" + t["status"], "run": run, "step": bad["i"], "detail": bad})
    names_e = [s for s in te["steps"] if s["op"] == "capture"]
    names_a = {s["name"] for s in ta["steps"] if s["op"] == "capture" and s["status"] == "ok"}
    for s in names_e:
        i = s["name"]
        name = s["name"]
        if i not in names_a:
            problems.append({"kind": "capture_missing", "capture": name})
            continue
        pe, pa = (os.path.join(d, "captures", name) for d in (expected_dir, actual_dir))
        spec = regions["captures"].get(name) if regions and "captures" in regions else regions
        v = compare.compare(png.read(pe + ".png"), png.read(pa + ".png"), spec)
        d = axdiff.diff(_load(pe + ".ax.json"), _load(pa + ".ax.json"), frame_tol)
        caps.append({"capture": name, "pixels": v["status"], "failed_regions": v["failed"],
                     "summary": compare.summary(v), "ax": "fail" if d else "pass", "ax_diffs": d})
        if v["status"] != "pass" or d:
            problems.append({"kind": "capture_differs", "capture": name})
    return {"v": VERSION, "status": "fail" if problems else "pass", "problems": problems, "captures": caps}


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(prog="python3 -m qa.visual.inputscript")
    sub = ap.add_subparsers(dest="cmd", required=True)
    c = sub.add_parser("check")
    c.add_argument("script")
    r = sub.add_parser("replay")
    r.add_argument("script")
    r.add_argument("--fake-demo", action="store_true", required=True,
                   help="drive the local fake demo app (test configuration only)")
    r.add_argument("--aa", default="grid4")
    r.add_argument("--out", required=True)
    g = sub.add_parser("grade")
    g.add_argument("expected")
    g.add_argument("actual")
    g.add_argument("--regions")
    g.add_argument("--out")
    a = ap.parse_args(argv)
    try:
        if a.cmd == "check":
            s = _load(a.script)
            print(f"OK {script_sha256(s)}")
            return 0
        if a.cmd == "replay":
            from .fake_app import FakeDemo
            t = replay(_load(a.script), FakeDemo(aa=a.aa), a.out)
            print(t["status"].upper())
            return 0 if t["status"] == "pass" else 1
        res = grade(a.expected, a.actual, _load(a.regions) if a.regions else None)
        if a.out:
            with open(a.out, "w") as f:
                json.dump(res, f, indent=1, sort_keys=True)
                f.write("\n")
        for cap in res["captures"]:
            print(f"{cap['capture']}: pixels {cap['summary']}; ax {cap['ax'].upper()}"
                  + "".join(f"\n  {d['kind'].upper()} {d['path']}" for d in cap["ax_diffs"]))
        for p in res["problems"]:
            if p["kind"] != "capture_differs":
                print(f"PROBLEM {json.dumps(p, sort_keys=True)}")
        print(res["status"].upper())
        return 0 if res["status"] == "pass" else 1
    except (OSError, ValueError) as e:
        print(f"error: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
