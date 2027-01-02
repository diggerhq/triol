#!/usr/bin/env python3
"""H04 import inventory and child-ticket routing (original, stdlib).

Fetches the pinned archive of the app named in app.json through E01's tools
(research/v2-targets, used read-only), re-reads every Mach-O image with both of
E01's readers (ours and llvm-nm/llvm-objdump, which must agree), and routes
each symbol the launch image imports to the ticket that must provide it
(routing.json). It writes inventory/<app>.json; by default it regenerates and
requires byte equality.

Usage:
  imports.py [--cache DIR] [--out DIR] [--write] [--no-second-reader]
Exit 1 and `REJECT <CODE>: reason` on BAD_HASH, UNROUTED, UNKNOWN_TICKET,
LAUNCH_IMAGE, DRIFT or any E01 rejection.
"""
import hashlib
import json
import os
import re
import shutil
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
REPO = os.path.dirname(os.path.dirname(ROOT))
E01_TOOLS = os.path.join(REPO, "research", "v2-targets", "tools")
sys.path.insert(0, E01_TOOLS)
import acquire  # noqa: E402
import inventory as e01  # noqa: E402
import macho  # noqa: E402
from macho import Reject  # noqa: E402

PREFIXES = ("_OBJC_CLASS_$_", "_OBJC_METACLASS_$_", "_OBJC_EHTYPE_$_", "_OBJC_IVAR_$_")
# Dependencies the ticket gates separately, detected from observed imports.
GATES = {
    "metal": {"libs": ("Metal", "MetalKit", "MetalPerformanceShaders", "libswiftMetal.dylib"), "sym": r"^_?MTL"},
    "swiftui": {"libs": ("SwiftUI",), "sym": None},
    "hardware_acceleration": {"libs": ("Metal", "OpenGL", "IOSurface", "CoreVideo", "MetalKit"),
                              "sym": r"^_?(MTL|CGL|IOSurface|CVDisplayLink|CVMetal)"},
}


def load(name):
    with open(os.path.join(ROOT, name)) as f:
        return json.load(f)


def short(lib):
    """Install name to the routing key: framework name or dylib file name."""
    if lib.startswith("@"):
        return lib
    m = re.search(r"/([^/]+)\.framework/", lib)
    return m.group(1) if m else os.path.basename(lib)


def bare(sym):
    for p in PREFIXES:
        if sym.startswith(p):
            return sym[len(p):]
    return sym[1:] if sym.startswith("_") else sym


def known_tickets():
    with open(os.path.join(REPO, "planning", "tasks.json")) as f:
        t = json.load(f)
    t = t if isinstance(t, list) else t.get("tasks", t)
    ids = {x["id"] for x in t}
    ids |= {c["id"] for c in load("children.json")["proposed"]}
    return ids


def compile_rules(routing, tickets):
    rules = []
    for r in routing["rules"]:
        if r["ticket"] not in tickets:
            raise Reject("UNKNOWN_TICKET", f"routing rule {r['lib']} /{r['re']}/ names {r['ticket']}, "
                                           "which is neither in planning/tasks.json nor children.json")
        rules.append((r["lib"], re.compile(r["re"]), r["ticket"], r["group"]))
    return rules


def route(imports, rules):
    """imports: [{lib, name, weak}] -> routed list; Reject(UNROUTED) if any symbol has no rule."""
    out, missing = [], []
    for i in imports:
        lib, b = short(i["lib"]), bare(i["name"])
        hit = next(((t, g) for (l, rx, t, g) in rules if l == lib and rx.search(b)), None)
        if hit is None:
            missing.append(f"{lib}:{i['name']}")
            continue
        out.append({"lib": lib, "name": i["name"], "weak": i["weak"], "ticket": hit[0], "group": hit[1]})
    if missing:
        raise Reject("UNROUTED", f"{len(missing)} imports have no routing rule, first {missing[:5]}")
    return out


def gates(images):
    """Separate gates from the libraries and symbols the images actually import."""
    res = {}
    for g, spec in GATES.items():
        ev = set()
        for path, im in images.items():
            for d in im["dylibs"]:
                if short(d["name"]) in spec["libs"]:
                    ev.add(f"{path} links {short(d['name'])}")
            for i in im["imports"]:
                if spec["sym"] and re.search(spec["sym"], bare(i["name"])):
                    ev.add(f"{path} imports {i['name']}")
        res[g] = {"required": bool(ev), "evidence": sorted(ev)}
    return res


def tally(routed):
    libs, tickets, groups = {}, {}, {}
    for r in routed:
        l = libs.setdefault(r["lib"], {"total": 0, "tickets": {}})
        l["total"] += 1
        l["tickets"][r["ticket"]] = l["tickets"].get(r["ticket"], 0) + 1
        tickets[r["ticket"]] = tickets.get(r["ticket"], 0) + 1
        g = groups.setdefault(r["group"], {})
        g[r["ticket"]] = g.get(r["ticket"], 0) + 1
    return libs, tickets, groups


def build(app_cfg, archive, second_reader=True):
    entry = corpus_entry(app_cfg)
    acquire.verify(entry, archive)
    tmp = tempfile.mkdtemp(prefix="h04-")
    try:
        e01.extract(archive, tmp)
        root = os.path.realpath(tmp)
        summary, detail = e01.inventory_tree(root, entry, e01.load_registry(), second_reader)
        bundle = e01.find_bundle(root, entry)
        launch = app_cfg["launch_image"]
        lp = os.path.join(bundle, launch)
        if launch not in detail["images"] or not os.path.isfile(lp):
            raise Reject("LAUNCH_IMAGE", f"{launch} is not a Mach-O image in the bundle")
        with open(lp, "rb") as f:
            selectors = macho.read(f.read())["selectors"]
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    rules = compile_rules(load("routing.json"), known_tickets())
    images = detail["images"]
    routed = route(images[launch]["imports"], rules)
    on_demand = {}
    for path in sorted(images):
        if path == launch:
            continue
        r = route(images[path]["imports"], rules)
        on_demand[path] = {"role": images[path]["role"], "imports": len(r), "tickets": tally(r)[1]}
    libs, tickets, groups = tally(routed)
    inv = {
        "v": 0,
        "app": app_cfg["corpus_id"],
        "archive_sha256": entry["sha256"],
        "e01_detail_sha256": summary["detail_sha256"],
        "launch_image": launch,
        "linked": sorted(d["name"] for d in images[launch]["dylibs"]),
        "imports": len(routed),
        "weak_imports": sum(1 for r in routed if r["weak"]),
        "libraries": libs,
        "tickets": dict(sorted(tickets.items())),
        "groups": {k: dict(sorted(v.items())) for k, v in sorted(groups.items())},
        "selectors": {"count": len(selectors),
                      "sha256": hashlib.sha256("\n".join(selectors).encode()).hexdigest()},
        "gates": gates(images),
        "on_demand_images": on_demand,
        "symbols": sorted(routed, key=lambda r: (r["lib"], r["name"])),
    }
    return inv, selectors


def corpus_entry(app_cfg):
    corpus = json.load(open(acquire.CORPUS))
    e = next((a for a in corpus["apps"] if a["id"] == app_cfg["corpus_id"]), None)
    if e is None:
        raise Reject("UNPINNED", f"{app_cfg['corpus_id']} is not in the E01 corpus")
    if e["sha256"] != app_cfg["sha256"]:
        raise Reject("BAD_HASH", f"app.json pins {app_cfg['sha256']} but E01 pins {e['sha256']}")
    return e


def main(argv):
    args = argv[1:]
    opts = {"--cache": acquire.default_cache(), "--out": None}
    for k in list(opts):
        if k in args:
            i = args.index(k)
            opts[k] = args[i + 1]
            del args[i:i + 2]
    write = "--write" in args
    second = "--no-second-reader" not in args
    app_cfg = load("app.json")["app"]
    target = os.path.join(ROOT, "inventory", f"{app_cfg['corpus_id']}.json")
    try:
        path = acquire.fetch(corpus_entry(app_cfg), opts["--cache"])
        inv, selectors = build(app_cfg, path, second)
    except Reject as r:
        print(f"REJECT {r}")
        return 1
    text = json.dumps(inv, indent=1, sort_keys=True) + "\n"
    if opts["--out"]:
        os.makedirs(opts["--out"], exist_ok=True)
        with open(os.path.join(opts["--out"], f"{inv['app']}.selectors.txt"), "w") as f:
            f.write("\n".join(selectors) + "\n")
    if write:
        with open(target, "w") as f:
            f.write(text)
        print(f"WROTE {inv['app']} imports={inv['imports']} tickets={len(inv['tickets'])} selectors={inv['selectors']['count']}")
        return 0
    old = open(target).read() if os.path.exists(target) else None
    if old != text:
        print(f"REJECT DRIFT: regenerated inventory differs from inventory/{inv['app']}.json")
        return 1
    print(f"SAME {inv['app']} imports={inv['imports']} tickets={len(inv['tickets'])}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
