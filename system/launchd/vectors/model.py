"""Independent model of the bootstrap rules in vectors/v0.json (launchd-842 semantics
as README.md states them). Checks every step's `expect` without using the Rust code.
Run: python3 -I vectors/model.py vectors/v0.json
"""
import json, sys

OK, NOT_PRIV, UNKNOWN, ACTIVE = 0, 1100, 1102, 1103

def parents(d):
    kind, _, uid = d.partition("/")
    if kind == "gui":
        return ["gui/" + uid, "user/" + uid, "system"]
    if kind == "user":
        return ["user/" + uid, "system"]
    return ["system"]

def run(case):
    svcs = {}  # (domain, name) -> dict
    jobs = set()
    disabled = set()
    for j in case["jobs"]:
        jobs.add((j["domain"], j["label"]))
        for s in j["services"]:
            svcs[(j["domain"], s["name"])] = {"job": (j["domain"], j["label"]), "hide": s.get("hide", False), "active": False}
    bad = []
    for i, st in enumerate(case["steps"]):
        op = st["op"]
        if op in ("disable", "enable"):
            d, _, l = st["target"].rpartition("/")
            (disabled.add if op == "disable" else disabled.discard)((d, l))
            continue
        if op == "bootout":
            d, _, l = st["target"].rpartition("/")
            jobs.discard((d, l))
            svcs = {k: v for k, v in svcs.items() if v["job"] != (d, l)}
            continue
        frm = st["from"]
        if frm.startswith("job:"):
            d, _, l = frm[4:].rpartition("/")
            caller, domain = (d, l), d
        else:
            caller, domain = None, frm
        if op == "check_in":
            s = svcs.get((domain, st["name"]))
            if s is None:
                got = UNKNOWN
            elif s["job"] != caller:
                got = NOT_PRIV
            elif s["active"]:
                got = ACTIVE
            else:
                got, s["active"] = OK, True
        else:
            got = UNKNOWN
            for d in parents(domain):
                s = svcs.get((d, st["name"]))
                if s is not None:
                    hidden = s["hide"] and not s["active"]
                    got = UNKNOWN if hidden or s["job"] in disabled else OK
                    break
        if got != st["expect"]:
            bad.append(f'{case["name"]} step {i}: model {got}, vector {st["expect"]}')
    return bad

def main(path):
    v = json.load(open(path))
    assert v["v"] == 0
    bad = [b for c in v["cases"] for b in run(c)]
    steps = sum(len(c["steps"]) for c in v["cases"])
    for b in bad:
        print("MISMATCH", b)
    print(f'model: {len(v["cases"])} cases, {steps} steps, {len(bad)} mismatches')
    sys.exit(1 if bad else 0)

main(sys.argv[1])
