#!/usr/bin/env python3
"""Classify a tsrun transcript with A10's phases.classify, framing records on LF only.

Usage: classify.py PROFILE.json LOG [--system S --host-isa I --target-isa T --accel A] [--emulator-startup-s X]

Why a wrapper: tsrun writes one record per guest LF, keeping any CR inside the record. A10's phases.main
reads the log in text mode and calls str.splitlines(), which also splits on CR (and on \\x1c-\\x1e, \\x85,
U+2028), so everything after a CR becomes an untimestamped "line" that classify() skips. A shell that
redraws its prompt after a CR (zsh PROMPT_SP) is then invisible. This wrapper does not change the
classifier: it imports A10's tools/phases.py by path and only frames records on LF.
"""
import argparse, json, pathlib, sys
A10_TOOLS = pathlib.Path(__file__).resolve().parents[2] / "baselines" / "tools"
sys.path.insert(0, str(A10_TOOLS))
import phases  # noqa: E402  (A10, unmodified)

def records(data: bytes):
    text = data.decode("utf-8", "replace")
    out = text.split("\n")
    return out[:-1] if out and out[-1] == "" else out

def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("profile"); ap.add_argument("log")
    for k in ("system", "host_isa", "target_isa", "accel"): ap.add_argument("--" + k.replace("_", "-"))
    ap.add_argument("--emulator-startup-s", type=float)
    a = ap.parse_args(argv)
    prof = json.loads(pathlib.Path(a.profile).read_text())
    res = phases.classify(prof, records(pathlib.Path(a.log).read_bytes()))
    res = {"v": 0, "profile": prof["name"], "framing": "lf",
           **{k: getattr(a, k) for k in ("system", "host_isa", "target_isa", "accel")}, **res}
    if a.emulator_startup_s is not None:
        res["emulator_startup_s"] = a.emulator_startup_s
    print(json.dumps(res, indent=1, sort_keys=True))
    return 0 if res["status"] == "pass" else 1

if __name__ == "__main__":
    sys.exit(main())
