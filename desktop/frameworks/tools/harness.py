#!/usr/bin/env python3
"""H04 workflow harness: run the app workflow on a target and grade it (original, stdlib).

Targets
  tirol   the real path: the unchanged app in a Tirol guest under QEMU, software
          graphics through X01 (then M01), X03 shell, X04 input. Today it checks
          the guest sysroot for every install name the launch image links and
          the in-tree display path, and reports BLOCKED with the first cause.
  model   tests/model_editor.py, an original in-process fake editor used only to
          test this harness and its negative controls. It can never pass.

Verdicts (one of five): pass, fail, unsupported, blocked, flaky.
  pass     only for a guest run, graded against a recorded Mac reference, with
           every step equal on every repetition.
  fail     a step contradicts the reference, or the workflow's own invariants
           (saved bytes == typed text, reopen shows the saved bytes, quit exits 0).
  unsupported  a step hit a T0 UNSUPPORTED trap.
  blocked  no guest run possible, not a guest run, or the reference is not recorded.
  flaky    repetitions disagree.

Usage:
  harness.py run --target tirol|model [--mutate NAME] [--repeat N] [--sysroot DIR] [--out FILE]
  harness.py grade OBSERVATION.json [--reference FILE]
"""
import hashlib
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
REPO = os.path.dirname(os.path.dirname(ROOT))
VERDICTS = ("pass", "fail", "unsupported", "blocked", "flaky")
# In-tree pieces of the display path, in the order the app reaches them.
DISPLAY_PATH = [
    ("X01", "desktop/compositor", "guest compositor"),
    ("M01", "drivers/virtio-gpu", "virtio-gpu scanout"),
    ("X02", "desktop/wayland-client", "AppKit window protocol"),
    ("X03", "desktop/shell", "Tirol shell"),
    ("X04", "desktop/input", "keyboard to NSEvent"),
    ("Z01", "integration/system-image", "system image and `tirol run`"),
]


def load(path):
    with open(path) as f:
        return json.load(f)


def app_cfg():
    return load(os.path.join(ROOT, "app.json"))


def inventory(cfg):
    return load(os.path.join(ROOT, "inventory", f"{cfg['app']['corpus_id']}.json"))


def expected(cfg):
    """Facts the workflow implies by itself, independent of any Mac."""
    w = cfg["workflow"]
    data = w["text"].encode()
    return {
        "type": {"text": w["text"]},
        "save": {"front_title": w["file"], "file_sha256": hashlib.sha256(data).hexdigest()},
        "quit": {"exit_status": 0, "running": False},
        "reopen": {"front_title": w["file"], "text": w["text"]},
        "quit2": {"exit_status": 0, "running": False},
    }


# ---------------------------------------------------------------- targets

def run_tirol(cfg, sysroot):
    """Blocked-with-cause until the guest can load and show the app."""
    inv = inventory(cfg)
    by_lib = {}
    for s in inv["symbols"]:
        by_lib.setdefault(s["lib"], set()).add(s["ticket"])
    missing = []
    for name in inv["linked"]:
        p = os.path.join(sysroot, name.lstrip("/")) if sysroot else None
        if not p or not os.path.exists(p):
            short = name.rsplit("/", 1)[-1]
            key = next((k for k in by_lib if name.endswith("/" + k) or f"/{k}.framework/" in name), short)
            missing.append({"install_name": name, "tickets": sorted(by_lib.get(key, []))})
    display = [{"ticket": t, "path": p, "what": w, "present": os.path.isdir(os.path.join(REPO, p))}
               for t, p, w in DISPLAY_PATH]
    cause = None
    if missing:
        cause = (f"guest sysroot lacks {len(missing)} of {len(inv['linked'])} install names the launch image "
                 f"links; first {missing[0]['install_name']} ({', '.join(missing[0]['tickets'])})")
    elif not all(d["present"] for d in display):
        d = next(d for d in display if not d["present"])
        cause = f"display path incomplete: {d['ticket']} {d['what']} ({d['path']}) not in tree"
    else:
        cause = "no guest runner yet: Z01 `tirol run` would boot the image and drive the workflow"
    return {"target": "tirol", "guest": False, "app_sha256": cfg["app"]["sha256"], "blocked": cause,
            "sysroot": sysroot, "missing": missing, "display_path": display, "steps": []}


def run_model(cfg, mutate):
    sys.path.insert(0, os.path.join(ROOT, "tests"))
    import model_editor  # noqa: E402  test configuration only
    return model_editor.run(cfg["workflow"], mutate)


def run(target, repeat=1, mutate=None, sysroot=None):
    cfg = app_cfg()
    if target == "tirol":
        return [run_tirol(cfg, sysroot)]
    if target == "model":
        return [run_model(cfg, mutate) for _ in range(repeat)]
    raise SystemExit(f"unknown target {target}")


# ---------------------------------------------------------------- grading

def grade_one(obs, ref, exp):
    """-> (verdict, reasons) for one observation."""
    if obs.get("blocked"):
        return "blocked", [obs["blocked"]]
    reasons, verdict = [], None
    steps = {s["step"]: s for s in obs["steps"]}
    want_steps = [s["step"] for s in app_cfg()["workflow"]["steps"]]
    for name in want_steps:
        s = steps.get(name)
        if s is None:
            return "fail", [f"step {name} missing from observation"]
        if s.get("unsupported"):
            return "unsupported", [f"step {name}: T0 UNSUPPORTED {s['unsupported']}"]
        facts = s.get("facts", {})
        for k, v in exp.get(name, {}).items():
            if facts.get(k) != v:
                reasons.append(f"step {name}: {k} = {facts.get(k)!r}, workflow implies {v!r}")
        if ref.get("status") == "recorded":
            for k, v in ref["steps"].get(name, {}).items():
                if facts.get(k) != v:
                    reasons.append(f"step {name}: {k} = {facts.get(k)!r}, Mac reference {v!r}")
    if reasons:
        return "fail", reasons
    if not obs.get("guest"):
        verdict, reasons = "blocked", [f"target {obs['target']} is not a Tirol guest run; it cannot pass"]
    elif ref.get("status") != "recorded":
        verdict, reasons = "blocked", [f"Mac reference is {ref.get('status')!r}: {ref.get('blocked_by', '')}".strip()]
    elif obs.get("app_sha256") != app_cfg()["app"]["sha256"]:
        verdict, reasons = "fail", ["observed app archive is not the pinned one (not unchanged)"]
    else:
        verdict = "pass"
    return verdict, reasons


def grade(observations, ref):
    exp = expected(app_cfg())
    results = [grade_one(o, ref, exp) for o in observations]
    facts = [json.dumps([s.get("facts") for s in o.get("steps", [])], sort_keys=True) for o in observations]
    if len(set(facts)) > 1 or len({v for v, _ in results}) > 1:
        return {"verdict": "flaky", "reasons": [f"{len(observations)} repetitions disagree: {[v for v, _ in results]}"]}
    v, r = results[0]
    return {"verdict": v, "reasons": r}


def reference(path=None):
    return load(path or os.path.join(ROOT, app_cfg()["reference"]))


def main(argv):
    args = argv[1:]
    if not args or args[0] not in ("run", "grade"):
        print(__doc__)
        return 2
    opts = {"--target": "tirol", "--mutate": None, "--repeat": "1", "--sysroot": None, "--out": None, "--reference": None}
    cmd, rest = args[0], args[1:]
    for k in list(opts):
        if k in rest:
            i = rest.index(k)
            opts[k] = rest[i + 1]
            del rest[i:i + 2]
    if cmd == "run":
        obs = run(opts["--target"], int(opts["--repeat"]), opts["--mutate"], opts["--sysroot"])
    else:
        obs = load(rest[0])
        obs = obs if isinstance(obs, list) else [obs]
    g = grade(obs, reference(opts["--reference"]))
    out = {"observations": obs, **g}
    if opts["--out"]:
        with open(opts["--out"], "w") as f:
            json.dump(out, f, indent=1, sort_keys=True)
            f.write("\n")
    print(f"{g['verdict'].upper()} " + "; ".join(g["reasons"]))
    return 0 if g["verdict"] in VERDICTS else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
