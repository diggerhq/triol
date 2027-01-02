#!/usr/bin/env python3
"""P03: run the P01 offline build in the Tirol guest and grade it against the Mac reference.

Standard library only.

  benchmark.py plan                                   the graded steps (condition x variant x step)
  benchmark.py run --executor E --work DIR --out DIR  run every case cold then warm, then grade
  benchmark.py grade --reports DIR --out DIR          grade reports already on disk

Executors:
  guest         the real path: P02's job API (pilot/executor/executor.py). Blocked until it exists.
  stub-blocked  test configuration: every step blocked by the capabilities in requirements.json
                whose owning ticket is not in --accepted. Produces the blocked-step ranking.
  stub-replay   test configuration: replays the recorded Mac results in guest shape, to exercise
                the grader end to end. Never counts as a pass.

A case is graded pass only when its report came from the Tirol guest, met P01's frozen
expectation, matched the Mac outcome, re-ran its artifacts with the Mac's probe output, and agreed
between the cold and warm runs. Everything else is fail, unsupported, blocked or flaky.
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
WORKLOAD = os.path.join(ROOT, "pilot", "workload")
EXECUTOR = os.path.join(ROOT, "pilot", "executor", "executor.py")
sys.path.insert(0, WORKLOAD)
import workload  # noqa: E402  (P01, accepted)

CONDITIONS = ("cold", "warm")
STATUSES = ("pass", "fail", "unsupported", "blocked", "flaky")
GUEST = "tirol-guest"


def load(path):
    with open(path) as f:
        return json.load(f)


def dump(obj, path):
    with open(path, "w") as f:
        json.dump(obj, f, indent=1, sort_keys=True)
        f.write("\n")


JOB = load(workload.JOB)
REQ = load(os.path.join(HERE, "requirements.json"))
VARIANTS = {v["id"]: v for v in JOB["variants"]}


def mac_reference(variant_id, session="a"):
    return load(os.path.join(WORKLOAD, "evidence", "mac", session, variant_id, "result.json"))


def steps_for(variant_id):
    """Graded steps of one case: the stages P01 expects to run, then (for a build that should
    succeed) each semantic probe, which re-runs the built artifacts on the target."""
    v = VARIANTS[variant_id]
    steps = [{"step": s, "kind": "stage", "needs": REQ["steps"][s]} for s in v["expect"]["stages_run"]]
    if v["expect"]["verdict"] == "pass":
        steps += [{"step": "probe:" + p["id"], "kind": "probe", "needs": REQ["steps"]["probe"]}
                  for p in JOB["semantic_probes"]]
    return steps


def plan():
    return [dict(s, condition=c, variant=v) for c in CONDITIONS for v in VARIANTS for s in steps_for(v)]


# ---------------------------------------------------------------- executors

def request(variant_id, condition, cache_dir, out):
    return {"v": 0, "job": JOB["id"], "job_file": os.path.relpath(workload.JOB, ROOT), "variant": variant_id,
            "condition": condition, "cache_dir": cache_dir, "out": out,
            "argv": [s["argv"] for s in JOB["stages"]], "env": JOB["env"],
            "artifacts": [a["path"] for a in JOB["artifacts"]], "probes": JOB["semantic_probes"],
            "network": "deny"}


def blocked_report(req, executor, missing_for, detail):
    return {"v": 0, "job": JOB["id"], "variant": req["variant"], "executor": {"kind": executor},
            "cache": {"condition": req["condition"], "hits": 0},
            "blocked": [{"step": s["step"], "missing": missing_for(s), "detail": detail}
                        for s in steps_for(req["variant"])]}


# P02 refusal wording -> capability ids (requirements.json). P02 exits BLOCKED (3) with no result.json
# when a request needs a guest capability that is not accepted yet; its message names the tickets.
P02_BLOCKED = 3
P02_NAMES = {"C06": "dynamic_exec", "F09": "job_storage", "F06": "spawn_wait"}


def p02_request(req):
    """P02's request format (pilot/executor from_request): one argv per job. The first stage's
    real argv goes in; the whole P03 request rides along for an executor that runs stages."""
    stage = JOB["stages"][0]
    return {"v": 0, "workspace": req["cache_dir"], "argv": stage["argv"], "artifacts": req["artifacts"],
            "limits": {"timeout_s": stage["timeout_s"]}, "p03": req}


def exec_guest(req):
    """The real path through P02's job API. A refusal (exit 3) is the observed first divergence,
    recorded for every step with the capabilities P02 names."""
    if not os.path.exists(EXECUTOR):
        return blocked_report(req, GUEST, lambda s: ["job_api"],
                              "P02 job API (pilot/executor/executor.py) is not on this base")
    os.makedirs(req["out"], exist_ok=True)
    rpath = os.path.join(req["out"], "request.json")
    dump(p02_request(req), rpath)
    p = subprocess.run([sys.executable, EXECUTOR, "run", "--request", rpath, "--out", req["out"]],
                       stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=7200)
    res = os.path.join(req["out"], "result.json")
    msg = " ".join(p.stderr.split())[-400:]
    if p.returncode == P02_BLOCKED:
        missing = [c for t, c in P02_NAMES.items() if re.search(r"\b%s\b" % t, msg)] or ["job_api"]
        return blocked_report(req, GUEST, lambda s: missing, "P02 refused (exit 3): " + msg)
    if not os.path.exists(res):
        return blocked_report(req, GUEST, lambda s: ["job_api"],
                              "P02 exited %d without a result: %s" % (p.returncode, msg))
    r = load(res)
    if "executor" not in r:   # a raw P02 verdict, not a P01-shaped build report
        return {"v": 0, "variant": req["variant"], "executor": {"kind": GUEST},
                "unsupported": "P02 returned verdict %s without a P01 build report" % r.get("verdict")}
    return r


def exec_stub_blocked(req, accepted):
    def missing(s):
        return [c for c in s["needs"] if REQ["capabilities"][c]["owner"] not in accepted]
    return blocked_report(req, "stub:blocked", missing, "stub: capability owner not accepted (requirements.json)")


def exec_stub_replay(req):
    r = mac_reference(req["variant"])
    r["executor"] = {"kind": "stub:replay", "guest_boot_id": None}
    r["host"] = {"os": "darwin", "tirol": True, "native_reference": False, "tools": r["host"]["tools"]}
    r["cache"] = {"condition": req["condition"], "hits": 1 if req["condition"] == "warm" else 0}
    return r


def executor_fn(name, accepted):
    if name == "guest":
        return exec_guest
    if name == "stub-blocked":
        return lambda req: exec_stub_blocked(req, accepted)
    if name == "stub-replay":
        return exec_stub_replay
    raise SystemExit("unknown executor %s" % name)


def run_all(execute, work, reports):
    """Cold: each variant gets an empty cache. Warm: each variant reuses its cold run's cache.
    The work tree is always fresh; only the cache carries over."""
    os.makedirs(reports, exist_ok=True)
    for c in CONDITIONS:
        for v in VARIANTS:
            cache = os.path.join(work, "cache", v)
            if c == "cold":
                shutil.rmtree(cache, ignore_errors=True)
            os.makedirs(cache, exist_ok=True)
            out = os.path.join(work, "out", c, v)
            shutil.rmtree(out, ignore_errors=True)
            dump(execute(request(v, c, cache, out)), os.path.join(reports, "%s-%s.json" % (c, v)))


# ---------------------------------------------------------------- grading

def integrity(r, variant_id, condition):
    """Problems that make a report unusable as guest evidence, whatever its verdict says."""
    p = []
    kind = (r.get("executor") or {}).get("kind")
    if kind != GUEST and not str(kind).startswith("stub:"):
        p.append("unknown executor %r" % kind)
    host = r.get("host") or {}
    if host.get("os") != "darwin" or host.get("tirol") is not True:
        p.append("host shortcut: report did not come from the Tirol guest (host %s)" % host.get("os"))
    if host.get("native_reference"):
        p.append("report claims to be a native reference, not a guest run")
    if r.get("network_denied") is not True:
        p.append("network was not denied")
    if r.get("variant") != variant_id:
        p.append("variant %s != %s" % (r.get("variant"), variant_id))
    if r.get("source_sha256") != JOB["source"]["sha256"]:
        p.append("source digest differs from the P01 pin")
    if r.get("tree_sha256") != VARIANTS[variant_id]["tree_sha256"]:
        p.append("tree digest differs: mutation not applied as frozen")
    if (r.get("cache") or {}).get("condition") != condition:
        p.append("cache condition %s != %s" % ((r.get("cache") or {}).get("condition"), condition))
    if condition == "warm" and not (r.get("cache") or {}).get("hits"):
        p.append("warm run reports no cache hits: not a warm run")
    return p


def skips(r, variant_id):
    p = []
    names = [s.get("name") for s in r.get("stages", [])]
    for want in VARIANTS[variant_id]["expect"]["stages_run"]:
        if want not in names:
            p.append("unacknowledged skip: stage %s missing from the report" % want)
    for s in r.get("stages", []):
        if s.get("skipped"):
            p.append("unacknowledged skip: stage %s marked skipped inside a graded report" % s.get("name"))
        elif s.get("exit") is None and not s.get("timed_out"):
            p.append("stage %s has no exit status" % s.get("name"))
    return p


def against_mac(r, mac):
    """Observable output vs the Mac. Control flow, exits and markers must always match. Output and
    artifact bytes must match too when the guest ran the same tool versions (unchanged binaries);
    with a different toolchain the byte differences are recorded, and usability is judged by
    re-running the artifacts (semantic probes), which must match exactly."""
    problems, notes = [], []
    same_tools = all(((r.get("host") or {}).get("tools") or {}).get(t, {}).get("version") ==
                     mac["host"]["tools"][t]["version"] for t in ("cc", "make"))
    for k in ("verdict", "failed_stage"):
        if r.get(k) != mac[k]:
            problems.append("%s %s != Mac %s" % (k, r.get(k), mac[k]))
    rs, ms = r.get("stages", []), mac["stages"]
    if [s.get("name") for s in rs] != [s["name"] for s in ms]:
        problems.append("stages %s != Mac %s" % ([s.get("name") for s in rs], [s["name"] for s in ms]))
    for a, b in zip(rs, ms):
        for k in ("exit", "markers"):
            if a.get(k) != b[k]:
                problems.append("%s %s %s != Mac %s" % (b["name"], k, a.get(k), b[k]))
        for k in ("stdout_sha256", "stderr_sha256"):
            if a.get(k) != b[k]:
                (problems if same_tools else notes).append("%s %s differs from Mac" % (b["name"], k))
    if r.get("artifacts") != mac["artifacts"]:
        (problems if same_tools else notes).append("artifact bytes differ from Mac")
    if mac["verdict"] == "pass":
        if not r.get("semantics"):
            problems.append("artifacts were not re-run on the target (no semantic probes)")
        elif r["semantics"] != mac["semantics"]:
            problems.append("artifact not usable like the Mac's: probes %s != %s" %
                            (json.dumps(r["semantics"])[:200], json.dumps(mac["semantics"])[:200]))
    return problems, notes, same_tools


def grade_case(r, variant_id, condition):
    steps = steps_for(variant_id)
    case = {"condition": condition, "variant": variant_id, "executor": None, "problems": [], "notes": [],
            "steps": {s["step"]: {"status": None} for s in steps}}
    if r is None:
        case.update(status="blocked", problems=["no report"])
        for s in case["steps"].values():
            s.update(status="blocked", missing=[], detail="not run")
        return case
    case["executor"] = (r.get("executor") or {}).get("kind")
    if r.get("blocked"):
        listed = {b["step"]: b for b in r["blocked"]}
        for name, s in case["steps"].items():
            b = listed.get(name)
            s.update(status="blocked", missing=b["missing"] if b else [],
                     detail=b["detail"] if b else "not reached after an earlier blocked step")
        case.update(status="blocked", problems=["blocked before completion"])
        return case
    if r.get("unsupported"):
        case.update(status="unsupported", problems=[str(r["unsupported"])])
        for s in case["steps"].values():
            s["status"] = "unsupported"
        return case
    probs = integrity(r, variant_id, condition) + skips(r, variant_id)
    if not probs:
        probs += workload.check_expectation(r, VARIANTS[variant_id])
        mp, notes, same = against_mac(r, mac_reference(variant_id))
        probs += mp
        case["notes"] = notes
        case["same_toolchain_as_mac"] = same
    case["problems"] = probs
    status = "fail" if probs else "pass"
    if status == "pass" and case["executor"] != GUEST:
        case["would_grade"] = "pass"
        case["problems"] = ["stub executor %s: grader self-test only, never a pass" % case["executor"]]
        status = "blocked"
    case["status"] = status
    for s in case["steps"].values():
        s["status"] = status
    case["outcome"] = workload.outcome(r) if status != "fail" else None
    return case


def grade(reports_dir):
    cases = []
    for c in CONDITIONS:
        for v in VARIANTS:
            p = os.path.join(reports_dir, "%s-%s.json" % (c, v))
            cases.append(grade_case(load(p) if os.path.exists(p) else None, v, c))
    # cold vs warm must agree. A fail stays a fail; a pass whose other condition was graded with a
    # different outcome (or status) is flaky, never the better of the two.
    for v in VARIANTS:
        pair = [k for k in cases if k["variant"] == v]
        for k, other in (pair, pair[::-1]):
            if k["status"] != "pass" or other["status"] not in ("pass", "fail"):
                continue
            if other["status"] != "pass" or k.get("outcome") != other.get("outcome"):
                k["problems"].append("cold and warm runs disagree")
                k["status"] = "flaky"
                for st in k["steps"].values():
                    st["status"] = "flaky"
    for k in cases:
        k.pop("outcome", None)
    return summarize(cases)


def summarize(cases):
    tally = {s: 0 for s in STATUSES}
    steps = {s: 0 for s in STATUSES}
    ranking = {}
    for k in cases:
        tally[k["status"]] += 1
        for name, s in k["steps"].items():
            steps[s["status"]] += 1
            for cap in s.get("missing", []):
                ranking.setdefault(cap, []).append("%s/%s/%s" % (k["condition"], k["variant"], name))
    ranked = sorted(({"capability": c, "owner": REQ["capabilities"].get(c, {}).get("owner", "?"),
                      "blocked_steps": len(v), "steps": v} for c, v in ranking.items()),
                    key=lambda x: (-x["blocked_steps"], x["capability"]))
    by_owner = {}
    for x in ranked:
        by_owner.setdefault(x["owner"], set()).update(x["steps"])
    owners = sorted(({"owner": o, "blocked_steps": len(s)} for o, s in by_owner.items()),
                    key=lambda x: (-x["blocked_steps"], x["owner"]))

    def ok(cond, variants):
        return any(k["status"] == "pass" for k in cases if k["condition"] == cond and k["variant"] in variants)
    fails = [v for v in VARIANTS if VARIANTS[v]["expect"]["verdict"] == "fail"]
    met = all(ok(c, ["pass"]) and ok(c, fails) for c in CONDITIONS)
    return {"v": 0, "job": JOB["id"], "mac_reference": "pilot/workload/evidence/mac (sessions a, b)",
            "acceptance": "met" if met else "not met",
            "acceptance_rule": "in both cold and warm: the good build and at least one intentional failure graded pass "
                               "against the Mac reference, from the Tirol guest, with no skips",
            "cases": tally, "steps": steps, "blocked_by_capability": ranked, "blocked_by_owner": owners,
            "detail": cases}


def markdown(s):
    out = ["# P03 grade: %s" % s["job"], "", "Acceptance: **%s** (%s)." % (s["acceptance"], s["acceptance_rule"]), "",
           "| | pass | fail | unsupported | blocked | flaky |", "|---|---|---|---|---|---|"]
    for k in ("cases", "steps"):
        out.append("| %s | %s |" % (k, " | ".join(str(s[k][x]) for x in STATUSES)))
    out += ["", "| Case | Executor | Status | First problem |", "|---|---|---|---|"]
    for k in s["detail"]:
        out.append("| %s/%s | %s | %s | %s |" % (k["condition"], k["variant"], k["executor"], k["status"],
                                                (k["problems"] or [""])[0]))
    if s["blocked_by_owner"]:
        out += ["", "Missing runtime features by blocked steps:", "", "| Owner | Blocked steps | Capabilities |",
                "|---|---|---|"]
        for o in s["blocked_by_owner"]:
            caps = ", ".join("%s (%d)" % (x["capability"], x["blocked_steps"])
                             for x in s["blocked_by_capability"] if x["owner"] == o["owner"])
            out.append("| %s | %d | %s |" % (o["owner"], o["blocked_steps"], caps))
    return "\n".join(out) + "\n"


def write_grade(s, out):
    os.makedirs(out, exist_ok=True)
    dump(s, os.path.join(out, "grade.json"))
    with open(os.path.join(out, "grade.md"), "w") as f:
        f.write(markdown(s))


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("plan")
    r = sub.add_parser("run")
    r.add_argument("--executor", required=True, choices=["guest", "stub-blocked", "stub-replay"])
    r.add_argument("--accepted", default="P01", help="comma-separated accepted tickets (stub-blocked)")
    r.add_argument("--work", required=True)
    r.add_argument("--out", required=True)
    g = sub.add_parser("grade")
    g.add_argument("--reports", required=True)
    g.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    if a.cmd == "plan":
        for s in plan():
            print("%s/%s/%s needs %s" % (s["condition"], s["variant"], s["step"], ",".join(s["needs"])))
        return 0
    if a.cmd == "run":
        reports = os.path.join(a.out, "reports")
        run_all(executor_fn(a.executor, set(filter(None, a.accepted.split(",")))), a.work, reports)
    else:
        reports = a.reports
    s = grade(reports)
    write_grade(s, a.out)
    sys.stdout.write(markdown(s))
    return 0


if __name__ == "__main__":
    sys.exit(main())
