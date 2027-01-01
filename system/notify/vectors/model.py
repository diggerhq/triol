#!/usr/bin/env python3
"""Independent model of notifyd's observable behaviour (libnotify semantics as pinned in
README), used to check the expected results in a vector file.

Run: python3 -I model.py v0.json          check every scenario's "expect"
     python3 -I model.py v0.json --emit   print the model's results (to review by hand)

Ops (processes are names; a killed process's registrations stop receiving):
  ["port",    proc, name, token]  register_mach_port_2        -> null
  ["check",   proc, name, token]  register_check_2            -> status
  ["post",    proc, name]         post_2                      -> [status, deliveries]
  ["suspend", proc, token]        suspend                     -> [status, deliveries]
  ["resume",  proc, token]        resume                      -> [status, deliveries]
  ["cancel",  proc, token]        cancel_2                    -> null
  ["poll",    proc, token]        check                       -> [changed, status]
  ["kill",    proc]                                           -> null
deliveries: sorted [proc, token] pairs received during the op.
"""
import json, sys

OK, INVALID_TOKEN, NO_NID = 0, 2, 60


def run(ops):
    regs = []  # dicts: proc, token, name, port, suspend, pending, changed
    dead = set()
    out = []

    def find(p, t):
        return next((r for r in regs if r["proc"] == p and r["token"] == t), None)

    for op in ops:
        kind, p = op[0], op[1]
        got = []
        if kind in ("port", "check"):
            name, token = op[2], op[3]
            ok = token != -1 and find(p, token) is None and name != ""
            if ok:
                regs.append(dict(proc=p, token=token, name=name, port=kind == "port",
                                 suspend=0, pending=False, changed=True))
            out.append(None if kind == "port" else (OK if ok else INVALID_TOKEN))
            continue
        if kind == "post":
            hits = [r for r in regs if r["name"] == op[2]]
            for r in hits:
                r["changed"] = True
                if r["port"]:
                    if r["suspend"]:
                        r["pending"] = True
                    elif r["proc"] not in dead:
                        got.append([r["proc"], r["token"]])
            # Deliveries to dead processes drop their registrations.
            regs[:] = [r for r in regs if not (r in hits and r["port"] and r["proc"] in dead
                                               and not r["suspend"])]
            out.append([OK if hits else NO_NID, sorted(got)])
        elif kind in ("suspend", "resume"):
            r = find(p, op[2])
            if r is None:
                out.append([INVALID_TOKEN, []])
                continue
            if kind == "suspend":
                r["suspend"] += 1
            else:
                r["suspend"] = max(0, r["suspend"] - 1)
                if r["suspend"] == 0 and r["pending"]:
                    r["pending"] = False
                    got.append([p, r["token"]])
            out.append([OK, sorted(got)])
        elif kind == "cancel":
            r = find(p, op[2])
            if r is not None:
                regs.remove(r)
            out.append(None)
        elif kind == "poll":
            r = find(p, op[2])
            if r is None:
                out.append([False, INVALID_TOKEN])
            else:
                out.append([r["changed"], OK])
                r["changed"] = False
        elif kind == "kill":
            dead.add(p)
            out.append(None)
        else:
            sys.exit(f"unknown op {op}")
    return out


def main():
    doc = json.load(open(sys.argv[1]))
    emit = "--emit" in sys.argv
    bad = 0
    for s in doc["scenarios"]:
        got = run(s["ops"])
        if emit:
            print(json.dumps({"name": s["name"], "expect": got}))
        elif got != s["expect"]:
            bad += 1
            print(f"MISMATCH {s['name']}\n  model:  {json.dumps(got)}\n  vector: {json.dumps(s['expect'])}")
    if not emit:
        print(f"model: {len(doc['scenarios']) - bad}/{len(doc['scenarios'])} scenarios agree")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
