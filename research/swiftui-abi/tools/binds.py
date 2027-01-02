#!/usr/bin/env python3
"""U14: list every SwiftUI bind of the E01 SwiftUI apps (original, stdlib + swift-demangle).

Input is E01's symbol-level detail (research/v2-targets/tools/inventory.py
--out DIR), which must hash to the detail_sha256 committed in E01's
inventory/<id>.json. Every import that resolves to SwiftUI.framework is
demangled with swift-demangle (-tree-only), classified by what it is (type
metadata, witness table or conformance, code) and by the type it belongs to
(its owner), and put in a feature group from features.json. Every Swift
runtime entry point (`_swift_*`) those images import is listed too.

Two round trips guard the demangling:
  symbol  swift-demangle --remangle-new must give back the exact mangled name (canonical).
  owner   the owner we record is mangled again by this tool as a bare type
          descriptor ($s<owner>Mn, or Mp for a protocol), demangled by
          swift-demangle, and its node tree must equal the owner's subtree in
          the symbol's own tree. An owner demangled to the wrong type fails.

Usage:
  binds.py build --detail DIR [--write]  regenerate binds.json, runtime.json,
                                         SUMMARY.md; compare, or rewrite with --write
  binds.py verify [--binds FILE]         round-trip every committed bind (no archives)
Exit 1 with `FAIL <CODE> <symbol>: reason` lines on any failure.
"""
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
E01 = os.path.join(os.path.dirname(ROOT), "v2-targets")
BINDS = os.path.join(ROOT, "binds.json")
RUNTIME = os.path.join(ROOT, "runtime.json")
SUMMARY = os.path.join(ROOT, "SUMMARY.md")
FEATURES = os.path.join(ROOT, "features.json")
SWIFTUI = "/System/Library/Frameworks/SwiftUI.framework/Versions/A/SwiftUI"

NOMINAL = {"Structure": "V", "Class": "C", "Enum": "O", "Protocol": "P", "TypeAlias": "a"}
# What each top-level node kind is, in the ticket's terms.
CLASS = {
    "NominalTypeDescriptor": "metadata", "TypeMetadataAccessFunction": "metadata",
    "TypeMetadata": "metadata", "ProtocolDescriptor": "metadata",
    "PropertyDescriptor": "metadata", "OpaqueTypeDescriptor": "metadata",
    "ProtocolRequirementsBaseDescriptor": "metadata", "AssociatedTypeDescriptor": "metadata",
    "ProtocolWitnessTable": "witness", "ProtocolConformanceDescriptor": "witness",
    "AssociatedConformanceDescriptor": "witness", "BaseConformanceDescriptor": "witness",
    "MethodDescriptor": "code", "DispatchThunk": "code", "Function": "code",
    "Static": "code", "Allocator": "code", "Constructor": "code", "Getter": "code",
    "Setter": "code", "ModifyAccessor": "code", "EnumCase": "code",
}


class Fail(Exception):
    def __init__(self, code, msg):
        super().__init__(f"{code}: {msg}")
        self.code = code


def canon(obj):
    return json.dumps(obj, sort_keys=True, separators=(",", ":")).encode()


def demangler():
    exe = os.environ.get("SWIFT_DEMANGLE") or shutil.which("swift-demangle")
    if not exe and os.path.exists("/usr/libexec/swift/bin/swift-demangle"):
        exe = "/usr/libexec/swift/bin/swift-demangle"  # Debian swiftlang
    if not exe:
        raise Fail("NO_DEMANGLER", "swift-demangle not found (set SWIFT_DEMANGLE)")
    return exe


def run_demangle(args, names):
    r = subprocess.run([demangler()] + args, input="\n".join(names) + "\n",
                       capture_output=True, text=True, check=True)
    return r.stdout


# ---- node trees -------------------------------------------------------------

class Node:
    __slots__ = ("kind", "text", "index", "children")

    def __init__(self, kind, text=None, index=None):
        self.kind, self.text, self.index, self.children = kind, text, index, []

    def key(self):
        return (self.kind, self.text, self.index, tuple(c.key() for c in self.children))


LINE = re.compile(r'^( *)kind=(\w+)(?:, text="(.*)")?(?:, index=(\d+))?$')


def parse_trees(out):
    """swift-demangle -tree-only output -> {mangled: root Node}."""
    trees, name, stack = {}, None, []
    for raw in out.split("\n"):
        if raw.startswith("Demangling for "):
            name, stack = raw[len("Demangling for "):], []
            continue
        m = LINE.match(raw)
        if not m or name is None:
            continue
        depth = len(m.group(1)) // 2
        n = Node(m.group(2), m.group(3), int(m.group(4)) if m.group(4) else None)
        del stack[depth:]
        if stack:
            stack[-1].children.append(n)
        else:
            trees[name] = n
        stack.append(n)
    return trees


def demangle_trees(names):
    trees = {}
    for i in range(0, len(names), 500):
        chunk = names[i:i + 500]
        trees.update(parse_trees(run_demangle(["-tree-only"], chunk)))
    return trees


# ---- owners -----------------------------------------------------------------

def unwrap_type(n):
    """Type / BoundGeneric* -> the nominal node, or None."""
    while n is not None:
        if n.kind in NOMINAL:
            return n
        if n.kind == "Type" or n.kind.startswith("BoundGeneric"):
            n = n.children[0] if n.children else None
        elif n.kind == "DependentGenericType":  # conditional conformance: <sig> Type
            n = n.children[1]
        else:
            return None
    return None


def first(n, kinds):
    if n.kind in kinds:
        return n
    for c in n.children:
        f = first(c, kinds)
        if f:
            return f
    return None


def context_owner(ctx):
    """An entity's context -> (owner nominal node or None, module name)."""
    if ctx.kind == "Module":
        return None, ctx.text
    if ctx.kind == "Extension":
        return unwrap_type(ctx.children[1]), ctx.children[0].text
    return unwrap_type(ctx), None


def entity_of(n):
    """Step through wrappers to the declared entity (Function, Variable, ...)."""
    while n.kind in ("Static", "Getter", "Setter", "ModifyAccessor", "MethodDescriptor",
                     "DispatchThunk", "PropertyDescriptor", "EnumCase", "OpaqueTypeDescriptor",
                     "OpaqueReturnTypeOf"):
        n = n.children[0]
    return n


def member_name(e):
    if e.kind in ("Allocator", "Constructor"):
        return "init"
    if e.kind == "Subscript":
        return "subscript"
    for c in e.children:
        if c.kind == "Identifier":
            return c.text
        if c.kind in ("LocalDeclName", "PrivateDeclName"):
            return c.children[-1].text
    return e.kind


def analyse(tree):
    """Root Global node -> dict(kind, cls, owner_node, member, protocol_node)."""
    top = tree.children[0]
    kind = top.kind
    if kind not in CLASS:
        raise Fail("UNKNOWN_KIND", kind)
    owner = member = proto = None
    module = None
    if kind in ("ProtocolConformanceDescriptor", "ProtocolWitnessTable"):
        conf = top.children[0]
        owner = unwrap_type(conf.children[0])
        proto = unwrap_type(conf.children[1])
    elif kind in ("NominalTypeDescriptor", "TypeMetadataAccessFunction", "TypeMetadata"):
        owner = unwrap_type(top.children[0])
    elif kind in ("ProtocolDescriptor", "ProtocolRequirementsBaseDescriptor",
                  "AssociatedConformanceDescriptor", "BaseConformanceDescriptor"):
        owner = first(top, {"Protocol"})
    elif kind == "AssociatedTypeDescriptor":
        ref = top.children[0]
        owner = unwrap_type(ref.children[1])
        member = ref.children[0].text
    else:
        e = entity_of(top)
        owner, module = context_owner(e.children[0])
        member = member_name(e)
    if owner is None and module is None:
        raise Fail("NO_OWNER", kind)
    return {"kind": kind, "cls": CLASS[kind], "owner_node": owner, "module": module,
            "member": member, "protocol_node": proto}


def owner_path(n):
    """Nominal node -> path segments, e.g. ["SwiftUI", "O Edge", "V Corner"]."""
    ctx, name = n.children[0], n.children[1]
    if name.kind != "Identifier":
        raise Fail("UNNAMED_OWNER", f"{n.kind} named by {name.kind}")
    seg = f"{NOMINAL[n.kind]} {name.text}"
    if ctx.kind == "Module":
        return [ctx.text, seg]
    if ctx.kind == "Extension":
        return owner_path(unwrap_type(ctx.children[1])) + [f"E {ctx.children[0].text}", seg]
    if ctx.kind in NOMINAL:
        return owner_path(ctx) + [seg]
    raise Fail("OWNER_CONTEXT", ctx.kind)


def display(path):
    return ".".join(p.split(" ", 1)[1] if " " in p else p for p in path if not p.startswith("E "))


def ident(s):
    if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", s):
        raise Fail("BAD_IDENT", s)
    return f"{len(s)}{s}"


def mangle_owner(path):
    """Path segments -> a Swift mangled type descriptor for it, no substitutions."""
    mod = path[0]
    out = "So" if mod == "__C" else ("SC" if mod == "__C_Synthesized" else ident(mod))
    for seg in path[1:]:
        k, name = seg.split(" ", 1)
        out += (ident(name) + "E") if k == "E" else (ident(name) + k)
    return "$s" + out + ("Mp" if path[-1].startswith("P ") else "Mn")


def owner_subtree(tree):
    """The owner nominal node of a descriptor symbol built by mangle_owner."""
    top = tree.children[0]
    return first(top, set(NOMINAL))


# ---- features ---------------------------------------------------------------

def load_features():
    with open(FEATURES) as f:
        spec = json.load(f)
    return [(g["id"], g, [re.compile(r) for r in g["match"]]) for g in spec["features"]]


def feature_of(features, key):
    for fid, _, pats in features:
        if any(p.search(key) for p in pats):
            return fid
    return None


def feature_key(rec):
    k = rec["owner"]
    if rec.get("member"):
        k += "." + rec["member"]
    if rec.get("protocol"):
        k += ":" + rec["protocol"]
    return k


# ---- build ------------------------------------------------------------------

def load_detail(detail_dir):
    """{app: detail} for every E01 app whose images import SwiftUI, hash-checked."""
    apps = {}
    inv_dir = os.path.join(E01, "inventory")
    for fn in sorted(os.listdir(inv_dir)):
        inv = json.load(open(os.path.join(inv_dir, fn)))
        if not any("/SwiftUI.framework/" in k for k in inv["frameworks"]):
            continue
        app = inv["id"]
        p = os.path.join(detail_dir, f"{app}.detail.json")
        if not os.path.exists(p):
            raise Fail("MISSING_DETAIL", f"{app}: no {p}")
        d = json.load(open(p))
        if hashlib.sha256(canon(d)).hexdigest() != inv["detail_sha256"]:
            raise Fail("DETAIL_HASH", f"{app}: detail does not hash to E01's detail_sha256")
        apps[app] = d
    return apps


def collect(apps):
    """-> ({symbol: {app: weak_any}}, {runtime_symbol: set(apps)}, sites)."""
    syms, runtime, sites = {}, {}, 0
    for app, d in apps.items():
        for rel, im in d["images"].items():
            lm = {x["name"]: x["resolved"] for x in im["dylibs"]}
            ui = [i for i in im["imports"] if lm.get(i["lib"], ["", ""])[1] == SWIFTUI]
            if not ui:
                continue
            for i in ui:
                sites += 1
                s = syms.setdefault(i["name"], {})
                s[app] = s.get(app, False) or bool(i["weak"])
            for i in im["imports"]:
                n = i["name"]
                if n.startswith("_swift_") and not n.startswith("_swift_FORCE_LOAD"):
                    runtime.setdefault(n, set()).add(app)
    return syms, runtime, sites


def build(detail_dir):
    apps = load_detail(detail_dir)
    syms, runtime, sites = collect(apps)
    names = sorted(syms)
    mangled = [n[1:] if n.startswith("_$s") else n for n in names]
    trees = demangle_trees(mangled)
    feats = load_features()
    binds, errors = [], []
    for sym, m in zip(names, mangled):
        try:
            if m not in trees:
                raise Fail("NOT_SWIFT", "swift-demangle gave no tree")
            a = analyse(trees[m])
            rec = {"symbol": sym, "kind": a["kind"], "class": a["cls"]}
            if a["owner_node"] is not None:
                path = owner_path(a["owner_node"])
                rec["owner"], rec["owner_path"] = display(path), path
            else:
                rec["owner"], rec["owner_path"] = a["module"], [a["module"]]
            if a["member"]:
                rec["member"] = a["member"]
            if a["protocol_node"] is not None:
                rec["protocol"] = display(owner_path(a["protocol_node"]))
            f = feature_of(feats, feature_key(rec))
            if f is None:
                raise Fail("NO_FEATURE", feature_key(rec))
            rec["feature"] = f
            rec["apps"] = sorted(syms[sym])
            rec["weak_in"] = sorted(a for a, w in syms[sym].items() if w)
            binds.append(rec)
        except Fail as e:
            errors.append(f"FAIL {e.code} {sym}: {e}")
    if errors:
        raise Fail("BUILD", "\n".join(errors))
    out = {
        "v": 0, "owner": "U14",
        "source": {"e01_detail_sha256": {a: json.load(open(os.path.join(E01, "inventory", f"{a}.json")))["detail_sha256"] for a in apps},
                   "library": SWIFTUI, "import_sites": sites},
        "apps": sorted(apps),
        "binds": binds,
    }
    rt = runtime_report(runtime, apps)
    return out, rt, summary(out, rt, feats)


RUNTIME_FEATURES = [
    ("opaque result types", r"Opaque"),
    ("generic metadata and witness tables", r"GenericMetadata|WitnessTable|getAssociated|TupleTypeMetadata|FunctionTypeMetadata|ExistentialTypeMetadata|getTypeByMangled|MetatypeMetadata|checkMetadataState|allocateGeneric|initStructMetadata|initEnumMetadata|initClassMetadata|updateClassMetadata|ForeignTypeMetadata|getCanonical|instantiateConcrete|getObjCClassMetadata|getObjCClassFromMetadata|conformsToProtocol|getSingletonMetadata|TupleTypeLayout|getObjectType|runtimeSupports"),
    ("key paths", r"KeyPath|keyPath"),
    ("concurrency", r"task_|_Concurrency|continuation|Actor|executor|Executor|job_|asyncLet|taskGroup|async_"),
    ("Objective-C bridging", r"ObjC|objc|bridge|Bridge"),
    ("reference counting and allocation", r"retain|release|Retain|Release|allocObject|deallocClassInstance|allocBox|deallocObject|Unowned|weak|Weak|isUniquelyReferenced|allocEmptyBox|deallocUninitialized|deallocPartial|initStackObject|beginAccess|endAccess|slowAlloc|slowDealloc|Box|setDeallocating|initStaticObject|isaMask|coroFrameAlloc|isStackAllocationSafe"),
    ("once and stdlib support", r"_swift_once|stdlib_random"),
    ("dynamic casts and existentials", r"dynamicCast|getDynamicType|Existential|isClassType|isEscapingClosure"),
    ("errors", r"[Ee]rror|willThrow"),
    ("enum payloads and value witnesses", r"Enum|Multi|storeEnum|getEnum|arrayInit|arrayAssign|arrayDestroy|ValueWitness"),
]


def runtime_report(runtime, apps):
    groups = {}
    for n in sorted(runtime):
        g = next((name for name, pat in RUNTIME_FEATURES if re.search(pat, n)), "other")
        groups.setdefault(g, []).append({"symbol": n, "apps": sorted(runtime[n])})
    return {"v": 0, "owner": "U14", "apps": sorted(apps),
            "note": "Swift runtime entry points (`_swift_*`) imported by images that bind SwiftUI",
            "features": groups}


def summary(out, rt, feats):
    b = out["binds"]
    apps = out["apps"]
    L = ["# U14 summary (generated by tools/binds.py, do not edit)", ""]
    L.append(f"{len(b)} distinct SwiftUI symbols bound by {len(apps)} apps "
             f"({out['source']['import_sites']} import sites in their images).")
    L.append("")
    cls = {}
    for r in b:
        cls.setdefault(r["class"], {}).setdefault(r["kind"], 0)
        cls[r["class"]][r["kind"]] += 1
    L += ["## By what they are", "", "| class | kind | symbols |", "|---|---|---|"]
    for c in ("metadata", "witness", "code"):
        for k, v in sorted(cls.get(c, {}).items(), key=lambda kv: -kv[1]):
            L.append(f"| {c} | {k} | {v} |")
    L += ["", "## By feature", "",
          "Features in the order of features.json; `apps complete` counts apps whose every SwiftUI bind is covered once this row and all rows above it are implemented.",
          "", "| # | feature | ticket | symbols | metadata | witness | code | apps using | apps complete |", "|---|---|---|---|---|---|---|---|---|"]
    need = {a: {r["feature"] for r in b if a in r["apps"]} for a in apps}
    done = set()
    for i, (fid, g, _) in enumerate(feats, 1):
        rs = [r for r in b if r["feature"] == fid]
        done.add(fid)
        complete = sum(1 for a in apps if need[a] <= done)
        users = len({a for r in rs for a in r["apps"]})
        c = lambda k: sum(1 for r in rs if r["class"] == k)
        L.append(f"| {i} | {fid} | {g['ticket']} | {len(rs)} | {c('metadata')} | {c('witness')} | {c('code')} | {users} | {complete} |")
    L += ["", "## App-first plan", "",
          "Apps ordered by how few SwiftUI binds they need; `cumulative` is the union of binds needed to run every app up to that row.",
          "", "| # | app | binds | cumulative | new |", "|---|---|---|---|---|"]
    have = set()
    for i, a in enumerate(sorted(apps, key=lambda a: (sum(1 for r in b if a in r["apps"]), a)), 1):
        mine = {r["symbol"] for r in b if a in r["apps"]}
        new = len(mine - have)
        have |= mine
        L.append(f"| {i} | {a} | {len(mine)} | {len(have)} | {new} |")
    L += ["", "## By app", "", "| app | symbols | features | weak |", "|---|---|---|---|"]
    for a in apps:
        rs = [r for r in b if a in r["apps"]]
        L.append(f"| {a} | {len(rs)} | {len(need[a])} | {sum(1 for r in rs if a in r['weak_in'])} |")
    L += ["", "## Most-bound owners", "", "| owner | symbols | apps |", "|---|---|---|"]
    own = {}
    for r in b:
        o = own.setdefault(r["owner"], [0, set()])
        o[0] += 1
        o[1].update(r["apps"])
    for o, (n, s) in sorted(own.items(), key=lambda kv: (-len(kv[1][1]), -kv[1][0], kv[0]))[:40]:
        L.append(f"| `{o}` | {n} | {len(s)} |")
    L += ["", "## Swift runtime entry points", "", "| runtime feature | entry points | apps |", "|---|---|---|"]
    for g, rs in sorted(rt["features"].items(), key=lambda kv: -len(kv[1])):
        L.append(f"| {g} | {len(rs)} | {len({a for r in rs for a in r['apps']})} |")
    return "\n".join(L) + "\n"


def dump(obj):
    return json.dumps(obj, indent=1, sort_keys=True) + "\n"


# ---- verify -----------------------------------------------------------------

def verify(binds):
    """Round-trip every bind: the symbol, then its owner. Returns error lines."""
    errors = []
    recs = binds["binds"]
    mangled = [r["symbol"][1:] if r["symbol"].startswith("_$s") else r["symbol"] for r in recs]
    back = run_demangle(["--remangle-new"], mangled).split("\n")
    for r, m, b in zip(recs, mangled, back):
        if b != m:
            errors.append(f"FAIL NOT_ROUNDTRIP {r['symbol']}: remangled as {b!r}")
    trees = demangle_trees(mangled)
    descs, want = [], []
    for r, m in zip(recs, mangled):
        t = trees.get(m)
        if t is None:
            errors.append(f"FAIL NOT_SWIFT {r['symbol']}: no tree")
            continue
        try:
            a = analyse(t)
        except Fail as e:
            errors.append(f"FAIL {e.code} {r['symbol']}: {e}")
            continue
        if a["kind"] != r["kind"]:
            errors.append(f"FAIL WRONG_KIND {r['symbol']}: recorded {r['kind']}, is {a['kind']}")
        if len(r["owner_path"]) == 1:  # a module-level entity: no type to remangle
            if a["owner_node"] is not None or a["module"] != r["owner"] or not m.startswith("$s" + ident(r["owner"])):
                errors.append(f"FAIL WRONG_TYPE {r['symbol']}: recorded module {r['owner']}")
            continue
        if a["owner_node"] is None:
            errors.append(f"FAIL WRONG_TYPE {r['symbol']}: recorded owner {r['owner']}, symbol has none")
            continue
        try:
            d = mangle_owner(r["owner_path"])
        except Fail as e:
            errors.append(f"FAIL {e.code} {r['symbol']}: {e}")
            continue
        descs.append(d)
        want.append((r, a["owner_node"]))
    dtrees = demangle_trees(sorted(set(descs)))
    for d, (r, node) in zip(descs, want):
        t = dtrees.get(d)
        got = owner_subtree(t) if t is not None else None
        if got is None or got.key() != node.key():
            errors.append(f"FAIL WRONG_TYPE {r['symbol']}: recorded owner {r['owner']} "
                          f"remangles as {d}, which is not the type in the symbol")
        elif display(r["owner_path"]) != r["owner"]:
            errors.append(f"FAIL WRONG_TYPE {r['symbol']}: owner name {r['owner']} does not match its path")
    errors += verify_spelling(recs, descs)
    return errors


WHOLE = {"NominalTypeDescriptor": "Mn", "TypeMetadataAccessFunction": "Ma", "TypeMetadata": "N",
         "ProtocolDescriptor": "Mp"}


def verify_spelling(recs, descs):
    """Independent of which node analyse() picked: the recorded owner, mangled
    and canonicalised by swift-demangle --remangle-new, must spell the symbol
    itself (plain descriptors), rebuild it (associated type descriptors), or
    be its leading type (everything else: the first thing a Swift symbol
    mangles is its context or conforming type). Sugared Optional (`xSg`)
    conformances cannot be spelled from an unbound owner and are skipped."""
    errors = []
    todo = [r for r in recs if len(r["owner_path"]) > 1]
    naive = {}
    for r in todo:
        try:
            naive[r["symbol"]] = mangle_owner(r["owner_path"])
        except Fail:
            pass  # reported above
    extra = {}
    for r in todo:
        if r["kind"] == "AssociatedTypeDescriptor" and r["symbol"] in naive and r.get("member"):
            extra[r["symbol"]] = "$s" + ident(r["member"]) + naive[r["symbol"]][2:-2] + "Tl"
    ask = sorted(set(naive.values()) | set(extra.values()))
    canon = dict(zip(ask, run_demangle(["--remangle-new"], ask).split("\n")))
    for r in todo:
        if r["symbol"] not in naive:
            continue
        m = r["symbol"][1:] if r["symbol"].startswith("_$s") else r["symbol"]
        owner = canon[naive[r["symbol"]]][:-2]
        if r["kind"] in WHOLE:
            ok = m == owner + WHOLE[r["kind"]]
        elif r["kind"] == "AssociatedTypeDescriptor":
            ok = m == canon.get(extra.get(r["symbol"]))
        elif r["owner"] == "Swift.Optional" and m.startswith("$sx") and "Sg" in m:
            continue
        else:
            ok = m.startswith(owner)
        if not ok:
            errors.append(f"FAIL WRONG_TYPE {r['symbol']}: recorded owner {r['owner']} ({owner}) "
                          f"does not spell the symbol")
    return errors


def main(argv):
    args = argv[1:]
    if not args:
        print(__doc__, file=sys.stderr)
        return 2
    try:
        if args[0] == "verify":
            path = args[args.index("--binds") + 1] if "--binds" in args else BINDS
            errs = verify(json.load(open(path)))
            for e in errs:
                print(e)
            n = len(json.load(open(path))["binds"])
            print(f"{'FAIL' if errs else 'OK'} verify: {n} binds, {len(errs)} failures")
            return 1 if errs else 0
        if args[0] == "build":
            detail = args[args.index("--detail") + 1]
            out, rt, md = build(detail)
            files = [(BINDS, dump(out)), (RUNTIME, dump(rt)), (SUMMARY, md)]
            if "--write" in args:
                for p, s in files:
                    open(p, "w").write(s)
                print(f"WROTE {len(out['binds'])} binds")
                return 0
            bad = [os.path.basename(p) for p, s in files if not os.path.exists(p) or open(p).read() != s]
            for b in bad:
                print(f"FAIL DRIFT {b}: regenerated output differs from the committed file")
            print(f"{'FAIL' if bad else 'SAME'} build: {len(out['binds'])} binds")
            return 1 if bad else 0
    except Fail as e:
        print(f"FAIL {e}")
        return 1
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
