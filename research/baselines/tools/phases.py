#!/usr/bin/env python3
"""Classify a tsrun transcript against a boot profile and print one JSON result.

Usage: phases.py PROFILE.json LOG [--system S --host-isa I --target-isa T --accel A]

A profile lists ordered phases, each with regex patterns. The first line matching a phase records
its timestamp. Status rules (checked in this order):
  fail     a "fail" pattern matched (panic, firmware error ...); first_divergence names it
  pass     the final phase was reached, in order, and no fail pattern matched before it
  timeout  the capture ended by timeout before the final phase
  fail     otherwise (the process exited early); first_divergence names the first missing phase
Phases reached out of order are reported and make the result fail. The emulator-startup phase
(first output) is reported separately from guest phases so startup cost is not counted as guest time.
"""
import argparse, json, re, sys

END = re.compile(r"^# tsrun end reason=(\w+) rc=(-?\w+) wall=([\d.]+)")

def classify(profile, lines):
    phases = profile["phases"]; fails = [re.compile(p) for p in profile.get("fail", [])]
    pats = [(ph["name"], [re.compile(p) for p in ph["match"]]) for ph in phases]
    seen, order, failure, end, first_t = {}, [], None, None, None
    for raw in lines:
        m = END.match(raw)
        if m:
            end = {"reason": m.group(1), "rc": m.group(2), "wall": float(m.group(3))}; continue
        t, _, text = raw.partition(" ")
        try: t = float(t)
        except ValueError: continue
        if first_t is None: first_t = t
        if failure is None:
            for f in fails:
                if f.search(text): failure = {"t": t, "pattern": f.pattern, "line": text[:200]}; break
        for name, ps in pats:
            if name not in seen and any(p.search(text) for p in ps):
                seen[name] = t; order.append(name)
    names = [n for n, _ in pats]
    in_order = [n for n in names if n in seen] == order and all(
        seen[a] <= seen[b] for a, b in zip(order, order[1:]))
    final = names[-1]
    res = {"phases": {n: seen.get(n) for n in names}, "first_output_s": first_t, "end": end,
           "in_order": in_order}
    if failure and (final not in seen or failure["t"] <= seen[final]):
        res["status"], res["first_divergence"] = "fail", failure
    elif final in seen and in_order and all(n in seen for n in names):
        res["status"] = "pass"
    elif final in seen and not in_order:
        res["status"], res["first_divergence"] = "fail", {"out_of_order": order}
    elif end and end["reason"] == "timeout":
        res["status"] = "timeout"; res["first_divergence"] = {"missing": next(n for n in names if n not in seen)}
    else:
        res["status"] = "fail"; res["first_divergence"] = {"missing": next((n for n in names if n not in seen), None)}
    if seen:
        g0 = seen.get(profile.get("guest_start", names[0]))
        if g0 is not None and final in seen: res["guest_to_final_s"] = round(seen[final] - g0, 3)
    return res

def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("profile"); ap.add_argument("log")
    for k in ("system", "host_isa", "target_isa", "accel"): ap.add_argument("--" + k.replace("_", "-"))
    a = ap.parse_args(argv)
    prof = json.load(open(a.profile))
    with open(a.log, encoding="utf-8", errors="replace") as f:
        res = classify(prof, f.read().splitlines())
    res = {"v": 0, "profile": prof["name"], **{k: getattr(a, k) for k in ("system", "host_isa", "target_isa", "accel")}, **res}
    print(json.dumps(res, indent=1, sort_keys=True))
    return 0 if res["status"] == "pass" else 1

if __name__ == "__main__":
    sys.exit(main())
