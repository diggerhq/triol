#!/usr/bin/env python3
"""Combine A03 metadata, A12 observations and providers.json into the C02 profile and ranked graph.

Usage: build.py [--write]. Deterministic. Without --write, exits 1 if the committed outputs differ.
"""
import glob
import hashlib
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402

PROFILE = "spec/dynamic/profile/%s.json" % c.TARGET
GRAPH = "spec/dynamic/profile/%s.graph.json" % c.TARGET
GRAPH_MD = "spec/dynamic/GRAPH.md"
SAMPLES = "spec/dynamic/vectors/samples.json"
STAGES = {"load": 0, "startup": 1, "call": 2}
SEVERITY = {"unsupported": 0, "needs-feature": 1, "planned": 2, "modeled": 3, "not-required": 4}
# A12 unsupported reasons observed on the target -> profile class. An unmapped reason stops the build.
A12_REASON_CLASS = {"thread_local_variables": "tls.descriptors"}
STATUSES = tuple(SEVERITY)


def tree_sha256(pattern):
    h = hashlib.sha256()
    for p in sorted(glob.glob(c.path(pattern), recursive=True)):
        if os.path.isfile(p):
            h.update(os.path.relpath(p, c.ROOT).encode() + b"\0" + c.sha256_file(p).encode() + b"\n")
    return h.hexdigest()


def inputs():
    files = [c.INVENTORY, c.FAMILIES, c.MANIFEST, c.PROVIDERS, c.TASKS, c.REAL, SAMPLES,
             "runtime/plan/vectors/v0.json"]
    out = [{"path": f, "sha256": c.sha256_file(c.path(f))} for f in files]
    out.append({"path": "runtime/plan/src/**", "sha256": tree_sha256("runtime/plan/src/**")})
    return out


def build():
    prov = c.load(c.PROVIDERS)
    inv = c.load(c.INVENTORY)
    fam = c.load(c.FAMILIES)
    real = c.load(c.REAL)
    tasks = {t["id"]: t for t in c.load(c.TASKS)}
    samples = c.load(SAMPLES)
    if real["sha256"] != inv["sha256"] or fam["sha256"] != inv["sha256"]:
        raise SystemExit("A03 inventory, families and real evidence disagree on the target digest")

    rejected = {}
    for reason in real["runs"]["survey_untouched"]["result"]["unsupported"]:
        if reason not in A12_REASON_CLASS:
            raise SystemExit("A12 reports %s on the target but no profile class maps it" % reason)
        rejected[A12_REASON_CLASS[reason]] = reason
    plan = real["runs"]["plan_untouched_with_provider"]["result"]
    modeled_ok = (plan.get("status") == "ok" and plan["unresolved_binds"] == 0
                  and plan.get("tlv", {}).get("count") == 1
                  and plan["main_binds"] == inv["fixups"]["bind_count"]
                  and plan["main_rebases"] == inv["fixups"]["rebase_count"])

    def blockers(providers, services):
        out = []
        for p in providers:
            if p not in tasks:
                raise SystemExit("unknown provider %s" % p)
            if tasks[p]["track"] != "core":
                out.append({"kind": "feature-track", "provider": p})
        for s in services:
            sp = prov["services"][s]["provider"]
            if sp is None:
                out.append({"kind": "no-provider", "service": s})
            elif sp not in tasks:
                raise SystemExit("unknown provider %s for %s" % (sp, s))
            elif tasks[sp]["track"] != "core":
                out.append({"kind": "feature-track", "service": s, "provider": sp})
        return out

    def status(item, bl):
        if item.get("not_required"):
            return "not-required"
        if any(b["kind"] in ("a12-unsupported", "no-provider") for b in bl):
            return "unsupported"
        if bl:
            return "needs-feature"
        if item.get("model") == "A12" and modeled_ok:
            return "modeled"
        return "planned"

    items = []
    for cl in prov["classes"]:
        bl = blockers(cl["providers"], cl.get("services", []))
        if cl["id"] in rejected:
            bl.insert(0, {"kind": "a12-unsupported", "reason": rejected[cl["id"]]})
        it = {"id": cl["id"], "kind": "class", "stage": cl["stage"], "what": cl["what"], "basis": cl["basis"],
              "providers": cl["providers"], "services": cl.get("services", []), "blockers": bl}
        if cl.get("not_required"):
            it["not_required"] = cl["not_required"]
        it["status"] = status(cl, bl)
        items.append(it)
    by_id = {i["id"]: i for i in items}

    # Stage of a service: earliest stage of anything that uses it.
    users = {s: [] for s in prov["services"]}
    imports = []
    for imp in inv["imports"]:
        name = imp["name"]
        family = next(f for f, names in fam["families"].items() if name in names)
        fdef = prov["families"][family]
        sdef = prov["symbols"].get(name, {})
        providers = sdef.get("providers", fdef["providers"])
        services = sdef.get("services", fdef["services"])
        bl = blockers(providers, services)
        cls = fdef.get("class")
        if cls:
            bl = [b for b in by_id[cls]["blockers"] if b["kind"] == "a12-unsupported"] + bl
        it = {"id": "import:" + name, "kind": "import", "symbol": name, "family": family, "stage": "call",
              "weak": imp["weak"], "lib_ordinal": imp["lib_ordinal"], "providers": providers,
              "services": services, "blockers": bl,
              "link": "unsupported" if cls in rejected else ("modeled" if modeled_ok else "planned"),
              "status": status({}, bl)}
        if sdef.get("note"):
            it["note"] = sdef["note"]
        imports.append(it)
        for s in services:
            users[s].append(("call", it["id"]))
    for it in items:
        for s in it["services"]:
            users[s].append((it["stage"], it["id"]))

    services = []
    for sid, sdef in sorted(prov["services"].items()):
        p = sdef["provider"]
        bl = blockers([], [sid])
        stage = min((u[0] for u in users[sid]), key=STAGES.get, default="call")
        services.append({"id": sid, "kind": "service", "stage": stage, "what": sdef["what"], "basis": sdef["basis"],
                         "providers": [p] if p else [], "services": [], "blockers": bl,
                         "used_by": sorted(u[1] for u in users[sid]), "status": status({}, bl)})

    sample_for = {}
    for s in samples["macho"] + samples["call"]:
        sample_for.setdefault(s["covers"], []).append(s["id"])
    nodes = [i for i in items + services if i["status"] != "not-required"]
    for n in nodes + imports:
        n["samples"] = sorted(sample_for.get(n["id"], []))

    def dependents(n):
        if n["kind"] == "service":
            return sum(1 for u in n["used_by"] if u.startswith("import:"))
        if n["id"] == "tls.descriptors":
            return sum(1 for i in imports if prov["families"][i["family"]].get("class") == n["id"])
        if n["id"] in ("load.dependency", "load.exports", "cache.none", "imports.weak"):
            return len(imports)
        return 0

    ranked = []
    for n in sorted(nodes, key=lambda n: (SEVERITY[n["status"]], STAGES[n["stage"]], -dependents(n), n["id"])):
        ranked.append({"rank": len(ranked) + 1, "id": n["id"], "status": n["status"], "stage": n["stage"],
                       "providers": n["providers"], "dependents": dependents(n), "blockers": n["blockers"],
                       "samples": n["samples"]})

    counts = {}
    for n in items + services + imports:
        counts.setdefault(n["kind"], {s: 0 for s in STATUSES})[n["status"]] += 1
    profile = {
        "v": 0, "target": c.TARGET, "sha256": inv["sha256"],
        "claim": "Plan only. No item is implemented or passing; 'modeled' means A12 plans it on target bytes "
                 "(synthetic provider for fixups), not that a provider exists.",
        "evidence": {"inputs": inputs(), "a12_first_divergence": real["runs"]["plan_untouched"]["result"],
                     "a12_diagnostic_next": real["runs"]["diag_notlv_no_provider"]["result"]},
        "counts": counts, "classes": items, "services": services, "imports": imports,
    }
    edges = []
    for n in items + services:
        if n["status"] == "not-required":
            continue
        if n["kind"] == "class":
            edges.append(["target", n["id"], "requires"])
        for p in n["providers"]:
            edges.append([n["id"], p, "provided_by"])
        for s in n["services"]:
            edges.append([n["id"], s, "uses"])
    fam_edges = set()
    for i in imports:
        fam_edges.add(("target", "family:" + i["family"], "imports"))
        for p in i["providers"]:
            fam_edges.add(("family:" + i["family"], p, "provided_by"))
        for s in i["services"]:
            fam_edges.add(("family:" + i["family"], s, "uses"))
        if prov["families"][i["family"]].get("class"):
            fam_edges.add(("family:" + i["family"], prov["families"][i["family"]]["class"], "needs"))
    edges += sorted(list(e) for e in fam_edges)
    graph = {"v": 0, "target": c.TARGET, "sha256": inv["sha256"],
             "rank_rule": "status (unsupported, needs-feature, planned, modeled), then stage (load, startup, call), "
                          "then imports that depend on it (desc), then id",
             "ranked": ranked, "edges": edges}
    return profile, graph


def render_md(profile, graph):
    L = ["# C02 ranked dependency graph: %s" % c.TARGET, "",
         "Generated by `tools/build.py` from `providers.json`, the A03 inventory and `evidence/real-jq.json`. "
         "Do not edit by hand. Rank rule: %s. Nothing here is implemented." % graph["rank_rule"], "",
         "| Rank | Item | Status | Stage | Provider | Imports | Blockers | Samples |",
         "|---|---|---|---|---|---|---|---|"]
    for r in graph["ranked"]:
        bl = "; ".join("%s %s" % (b["kind"], b.get("reason") or b.get("service") or b.get("provider"))
                       for b in r["blockers"])
        L.append("| %d | `%s` | %s | %s | %s | %d | %s | %s |" % (
            r["rank"], r["id"], r["status"], r["stage"], ", ".join(r["providers"]) or "none", r["dependents"],
            bl or "", ", ".join("`%s`" % s for s in r["samples"])))
    L += ["", "## Imports (%d, all strong, ordinal 1)" % len(profile["imports"]), "",
          "| Family | Count | Status counts | Services |", "|---|---|---|---|"]
    fams = {}
    for i in profile["imports"]:
        f = fams.setdefault(i["family"], {"n": 0, "st": {}, "svc": set()})
        f["n"] += 1
        f["st"][i["status"]] = f["st"].get(i["status"], 0) + 1
        f["svc"].update(i["services"])
    for name, f in sorted(fams.items(), key=lambda kv: -kv[1]["n"]):
        L.append("| %s | %d | %s | %s |" % (name, f["n"], ", ".join("%s %d" % kv for kv in sorted(f["st"].items())),
                                           ", ".join(sorted(f["svc"])) or "none"))
    L += ["", "```mermaid", "graph LR"]
    def nid(x):
        return re.sub(r"[^A-Za-z0-9]", "_", x)
    for a, b, kind in graph["edges"]:
        L.append('  %s["%s"] -->|%s| %s["%s"]' % (nid(a), a, kind, nid(b), b))
    L += ["```", ""]
    return "\n".join(L)


def main():
    profile, graph = build()
    outs = {PROFILE: c.dump(profile), GRAPH: c.dump(graph), GRAPH_MD: render_md(profile, graph)}
    bad = 0
    for rel, text in outs.items():
        if "--write" in sys.argv:
            os.makedirs(os.path.dirname(c.path(rel)), exist_ok=True)
            with open(c.path(rel), "w") as fh:
                fh.write(text)
        else:
            try:
                with open(c.path(rel)) as fh:
                    same = fh.read() == text
            except FileNotFoundError:
                same = False
            if not same:
                print("build.py: %s is stale; run tools/build.py --write" % rel, file=sys.stderr)
                bad = 1
    if not bad:
        print("build.py: %d ranked nodes, %d imports" % (len(graph["ranked"]), len(profile["imports"])))
    return bad


if __name__ == "__main__":
    sys.exit(main())
