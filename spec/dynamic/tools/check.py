#!/usr/bin/env python3
"""Validate the C02 profile: coverage, provider assignment, no false success, pinned evidence, rank order.

Usage:
  check.py                      check the committed profile and graph; exit 1 on any error
  check.py --vectors            run vectors/bad_profiles.json: every mutation must fail with its code
  check.py --json               machine-readable result
"""
import copy
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import build as b  # noqa: E402
import common as c  # noqa: E402

MISSING = ("unsupported", "needs-feature", "planned")
ALLOWED_NOW = ("pending",)


def check(profile, graph, samples):
    errs = []

    def e(code, where, msg):
        errs.append({"code": code, "where": where, "msg": msg})

    inv = c.load(c.INVENTORY)
    tasks = {t["id"]: t for t in c.load(c.TASKS)}
    if profile.get("sha256") != inv["sha256"] or graph.get("sha256") != inv["sha256"]:
        e("DIGEST", "sha256", "profile or graph is not about the A03 target bytes")
    for inp in profile.get("evidence", {}).get("inputs", []):
        cur = (b.tree_sha256(inp["path"]) if "*" in inp["path"]
               else c.sha256_file(c.path(inp["path"])) if os.path.exists(c.path(inp["path"])) else None)
        if cur != inp["sha256"]:
            e("DIGEST", inp["path"], "input changed since the profile was built")

    want = {(i["name"], i["weak"], i["lib_ordinal"]) for i in inv["imports"]}
    have = [(i.get("symbol"), i.get("weak"), i.get("lib_ordinal")) for i in profile.get("imports", [])]
    if len(have) != len(set(have)) or set(have) != want:
        e("COVERAGE", "imports", "imports differ from the A03 inventory: missing %s extra %s" % (
            sorted(n for n, _, _ in want - set(have))[:5], sorted(str(n) for n, _, _ in set(have) - want)[:5]))

    items = profile.get("classes", []) + profile.get("services", []) + profile.get("imports", [])
    for it in items:
        w = it.get("id")
        st = it.get("status")
        if st not in b.SEVERITY:
            e("FALSE_SUCCESS", w, "status %r is outside the plan vocabulary" % st)
            continue
        for p in it.get("providers", []):
            if p not in tasks:
                e("PROVIDER_UNKNOWN", w, "provider %s is not a registry ticket" % p)
        if st == "not-required":
            if not it.get("not_required"):
                e("NOT_REQUIRED_WITHOUT_REASON", w, "not-required needs an observed reason")
            continue
        if st != "unsupported" and not it.get("providers"):
            e("UNASSIGNED", w, "required item has no provider and is not marked unsupported")
        if st == "unsupported" and not it.get("blockers"):
            e("UNSUPPORTED_WITHOUT_BLOCKER", w, "unsupported must name its blocker")
        if st in ("modeled", "planned") and it.get("blockers"):
            e("FALSE_SUCCESS", w, "%s while blocked by %s" % (st, it["blockers"]))
        if it.get("kind") == "import" and it.get("link") == "modeled" and any(
                x.get("kind") == "a12-unsupported" for x in it.get("blockers", [])):
            e("FALSE_SUCCESS", w, "link modeled although A12 rejects its class")

    ids = {s["id"] for s in samples["macho"] + samples["call"]}
    for s in samples["call"]:
        if s.get("now") not in ALLOWED_NOW:
            e("FALSE_SUCCESS", s["id"], "call sample reports %r without a provider guest run" % s.get("now"))
    key = []
    for r in graph.get("ranked", []):
        if r["status"] in MISSING and not [x for x in r.get("samples", []) if x in ids]:
            e("MISSING_SAMPLE", r["id"], "missing class has no minimal sample")
        key.append((b.SEVERITY.get(r["status"], -1), b.STAGES.get(r["stage"], -1), -r["dependents"], r["id"]))
    if key != sorted(key):
        e("RANK", "ranked", "order does not follow the rank rule")
    ranked_ids = {r["id"] for r in graph.get("ranked", [])}
    for it in profile.get("classes", []) + profile.get("services", []):
        if it.get("status") != "not-required" and it["id"] not in ranked_ids:
            e("RANK", it["id"], "required item missing from the ranked graph")
    return errs


def locate(doc, path):
    cur = doc
    for k in path[:-1]:
        cur = next(x for x in cur if x.get("id") == k["id"]) if isinstance(k, dict) else cur[k]
    last = path[-1]
    if isinstance(last, dict):
        return cur, cur.index(next(x for x in cur if x.get("id") == last["id"]))
    return cur, last


def mutate(docs, ops):
    docs = copy.deepcopy(docs)
    for op in ops:
        parent, k = locate(docs[op["doc"]], op["path"])
        if op["op"] == "set":
            parent[k] = op["value"]
        elif op["op"] == "del":
            del parent[k]
    return docs


def committed():
    return {"profile": c.load(b.PROFILE), "graph": c.load(b.GRAPH), "samples": c.load(b.SAMPLES)}


def run_vectors():
    base = committed()
    bad = 0
    for v in c.load("spec/dynamic/vectors/bad_profiles.json")["cases"]:
        d = mutate(base, v["mutate"])
        codes = sorted({x["code"] for x in check(d["profile"], d["graph"], d["samples"])})
        ok = v["expect"] in codes
        bad += not ok
        print("%s %-32s expect %-28s got %s" % ("PASS" if ok else "FAIL", v["id"], v["expect"], codes))
    return bad


def main():
    if "--vectors" in sys.argv:
        bad = run_vectors()
        print("check.py: negative vectors, %d failed" % bad)
        return 1 if bad else 0
    d = committed()
    errs = check(d["profile"], d["graph"], d["samples"])
    if "--json" in sys.argv:
        print(json.dumps({"v": 0, "ok": not errs, "errors": errs}, indent=1))
    else:
        for x in errs:
            print("%s %s: %s" % (x["code"], x["where"], x["msg"]))
        print("check.py: %s (%d errors)" % ("PASS" if not errs else "FAIL", len(errs)))
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
