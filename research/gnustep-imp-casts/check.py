# SPDX-License-Identifier: Apache-2.0
"""Recheck the patch inventory offline or reproduce it against pinned source."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import json
import os
import re
import struct
import subprocess
import sys

PATCHES = sorted(Path("patches").glob("*.patch"))
CAST = re.compile(r"\(\(([\w *]+) \(\*\)\(([^()]*)\)\)(\w+(?:\[hash\])?)\)"
                  r"(?=\([^,]+,\s*(@selector\([\w:]+\)|[\w>-]+))")
G3 = "too many arguments to function call, expected 0"
TIM = {"pushRun:", "suggestMerge", "forceMerge", "mergeAtIndex:",
       "mergeLowRun:withRun:", "mergeHighRun:withRun:", "ensureTempCapacity:"}
FORWARD = ["conformsToProtocol:", "isKindOfClass:", "isMemberOfClass:"]


def require(condition, detail):
    if not condition:
        raise ValueError(detail)


def calls(patch):
    """Every new call has a single-line prototype, including calls inside macros."""
    line = None
    for row in patch.split("\n"):
        if row.startswith("@@ "):
            line = int(re.search(r"\+(\d+)", row)[1])
        elif line is not None and row.startswith("+"):
            require("..." not in row, f"variadic ABI at {line}")
            matches = list(CAST.finditer(row))
            require(len(matches) == len(re.findall(r"\(\s*\*\s*\)", row)), f"unparsed cast: {row}")
            for match in matches:
                yield line, match
            line += 1


def selectors(original, line, match):
    """Resolve literals, cached SELs and the few dynamic dispatch contracts."""
    _, _, imp, arg = match.groups()
    if arg.startswith("@selector("):
        return [arg[10:-1]]
    if arg == "tmp->sel":
        return ["atExit"]
    if arg == "_cmd":
        return FORWARD if imp == "msg" else [imp]
    if arg == "aSelector":
        # The enclosing NSProxy method determines the forwarded arity.
        before = "\n".join(original.split("\n")[:line])
        method = before.rsplit("- (id) performSelector:", 1)[1]
        return ["performSelector:" + "withObject:" * method.count("withObject:")]
    pattern = r"\b" + re.escape(arg) + r"\s*=\s*@selector\(([\w:]+)\)"
    names = re.findall(pattern, original)
    if len(set(names)) == 1:
        return names[:1]
    # Local 'sel' is reused in different functions in the collection sources.
    require(arg == "sel", f"ambiguous {arg} at {line}")
    return [re.findall(pattern, "\n".join(original.split("\n")[:line]))[-1]]


def abi(t):
    # Preserve C pointers, including NSZone* and NSRange*. Only erase object types.
    q = t["qualType"]
    if q in ("BOOL", "SEL", "NSUInteger", "NSRange"):
        return q
    value = t.get("desugaredQualType", q).replace(" ", "")
    if value in ("Class", "instancetype", "GSAttrInfo*", "NSDistantObject*",
                 "NSString*", "NSConnection*", "Protocol*") or re.fullmatch(
                     r"(?:id|NSDictionary\*)(?:<.*>)?|NSDictionary<.*>\*", value):
        return "id"
    return {"unsignedint": "unsigned", "constchar*": "const char*",
            "constvoid*": "const void*"}.get(value, value)


def declaration(command, source, selector):
    raw = subprocess.check_output(command + ["-fsyntax-only", "-Xclang", "-ast-dump=json",
                                  "-Xclang", "-ast-dump-filter=" + selector, str(source)],
                                  text=True, stderr=subprocess.PIPE)
    found = set()
    decoder = json.JSONDecoder()
    pos = 0
    while (pos := raw.find("{", pos)) >= 0:
        node, pos = decoder.raw_decode(raw, pos)
        if node.get("kind") != "ObjCMethodDecl" or node["name"] != selector:
            continue
        require(not node.get("variadic"), selector)
        args = [abi(p["type"]) for p in node.get("inner", []) if p["kind"] == "ParmVarDecl"]
        if selector.startswith("performSelector:"):
            require(args.pop(0) == "SEL", selector)
        found.add((abi(node["returnType"]), "id", "SEL", *args))
    require(len(found) == 1, (selector, found))
    return list(found.pop())


def audit(patch, sites, prototypes):
    actual = list(calls(patch))
    require(len(actual) == len(sites) > 0, "missing or extra cast")
    for (line, m), (number, imp, arg, names) in zip(actual, sites):
        require((line, m[3], m[4]) == (number, imp, arg) and names, (line, m[0]))
        sig = [m[1], *map(str.strip, m[2].split(","))]
        for name in names:
            require(sig == prototypes[name], f"wrong prototype at {line}: {name} {sig}")


def controls(data):
    sample = Path("patches/GSArray.m.patch").read_text()
    for replacement, reason in [("void (*)(id, SEL, NSUInteger)", "wrong prototype"),
                                ("id (*)(id, SEL, ...)", "variadic ABI"),
                                ("id (*)(id, SEL, unsigned)", "wrong prototype")]:
        mutant = sample.replace("id (*)(id, SEL, NSUInteger)", replacement, 1)
        try:
            audit(mutant, data["sites"]["GSArray.m"], data["prototypes"])
        except ValueError as error:
            require(reason in str(error), error)
        else:
            raise ValueError(f"audit accepted {replacement}")
    print("Rejected wrong return, variadic prototype and narrowed index")


def offline(data):
    require(len(PATCHES) == len(data["sites"]) == 21, "patch inventory")
    require(Path("patches/COPYING.LIB").is_file(), "missing licence")
    records = json.loads(Path("PROVENANCE.json").read_text())["records"]
    license_id, = (r["license"] for r in records if r["paths"] == ["patches/**"])
    require(license_id == "LGPL-2.0-or-later", license_id)
    for p in PATCHES:
        patch = p.read_text()
        require(patch.startswith(f"SPDX-License-Identifier: {license_id}\n")
                and "COPYING.LIB" in patch, p)
        name = patch.split("--- a/Source/")[1].split("\n")[0]
        require(Path(name).name == p.stem and "+++ b/Source/" + name + "\n" in patch, p)
        audit(patch, data["sites"][name], data["prototypes"])
    count = sum(map(len, data["sites"].values()))
    require(count == 121, count)
    print(f"{count} casts in {len(PATCHES)} patches agree with the recorded AST")
    controls(data)


def totals(report, data):
    rows = [line.split("\t") for line in report.splitlines()[1:]]
    require(len(rows) == len({row[0] for row in rows}) == 280, "inventory")
    targets = set(data["sites"]) | {"NSArray.m", "NSDictionary.m", "NSObject.m"}
    for name, before, after, revert in rows:
        if name in targets:
            require(after == "ok" and all(re.fullmatch(r"G3@\d+", x)
                                          for x in (before, revert)), name)
        else:
            require(before == after and after in ("ok", "fail") and revert == "-", name)
    counts = [sum(row[i] == "ok" for row in rows) for i in (1, 2)]
    require(counts == [215, 239], counts)
    print("215/280 -> 239/280 thin arm64 MH_OBJECTs, 24/24 single-cast reversions failed as expected")


def full(directory, src):
    compat = directory / "research/gnustep-objc4-compat"
    sys.path.insert(0, str(compat / "tools"))
    import layer
    gsc = str(directory / "research/gnustep-config")
    env, comp = layer.n011(gsc)
    _, flags = layer.base_cmd(gsc, str(src), str(directory / "work"), str(directory / "out"))
    cmd = [env.CC] + layer.layer_flags(str(compat / "include")) + flags
    print(env.clang_version(), env.TARGET, flush=True)
    source = src / "libs-base/Source"
    cfg = layer.load(layer.LAYER)
    require(subprocess.check_output(["git", "-C", source, "rev-parse", "HEAD"],
                                    text=True).strip() == cfg["libs_base"]["rev"], "libs-base pin")
    require(not subprocess.check_output(["git", "-C", source, "status", "--porcelain"]),
            "use a clean libs-base checkout")
    require((source.parent / "COPYING.LIB").read_bytes() ==
            Path("patches/COPYING.LIB").read_bytes(), "licence changed")
    paths = sorted(Path(p).relative_to(source).as_posix()
                   for p in comp.sources(str(src), "libs-base"))
    require(len(paths) == 280, "source inventory")
    patches = {t["file"]: (compat / t["patch"]).read_text() for t in cfg["tus"]}
    sites = {}
    for p in PATCHES:
        patch = p.read_text()
        old, new, _ = layer.parse_patch(patch)
        name = old.removeprefix("a/Source/")
        require(name in paths and new == "b/Source/" + name, p)
        original = (source / name).read_text()
        sites[name] = [[n, m[3], m[4], selectors(original, n, m)] for n, m in calls(patch)]
        patches[name] = patch
    require(len(patches) == 24, "expected 24 distinct units")
    for name, patch in patches.items():
        original = (source / name).read_text()
        fixed = layer.apply_patch(patch, original)
        # Undo exactly one cast. For macro definitions clang diagnoses the expansion.
        first = next(m for row in layer.added_lines(patch) for m in CAST.finditer(row))
        require(first[0] in fixed, name)
        mutant = fixed.replace(first[0], first[3], 1)
        for variant, body in [("fixed", fixed), ("revert", mutant)]:
            dest = directory / variant / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text(body)

    def compile_one(job):
        variant, name = job
        base = source if variant == "baseline" else directory / variant
        path = base / name
        out = directory / "objects" / variant / (name + ".o")
        out.parent.mkdir(parents=True, exist_ok=True)
        local = [] if variant == "baseline" else ["-iquote", str((source / name).parent)]
        run = subprocess.run(cmd + local + ["-x", comp.EXT[path.suffix], "-ferror-limit=0", "-c", str(path),
                             "-o", str(out)], capture_output=True, text=True, timeout=300)
        out.with_suffix(".log").write_text(run.stderr)
        if run.returncode == 0:
            with out.open("rb") as f:
                require(struct.unpack("<4I", f.read(16)) == layer.MH, out)
            require(variant != "revert", f"reverted call compiled: {name}")
            return "ok"
        first = next((s for s in run.stderr.splitlines() if "error:" in s), "")
        require(run.returncode == 1 and first and variant != "fixed", (job, first, out))
        if name in patches:
            require(first.startswith(str(path) + ":") and G3 in first, (job, first))
            return "G3@" + first[len(str(path)) + 1:].split(":")[0]
        require(G3 not in first, (job, first))
        return "fail"

    probe = directory / "headers.m"
    probe.write_text("#import <Foundation/Foundation.h>\n#import <GNUstepBase/NSObject+GNUstepBase.h>\n")
    names = sorted({s for group in sites.values() for *_, sels in group for s in sels})

    def lookup(sel):
        path = probe
        if sel in TIM:
            path = directory / "fixed/GSTimSort.m"
        elif sel == "newWithZone:value:at:":
            path = directory / "fixed/GSAttributedString.m"
        elif sel == "_countForObject:":
            path = source / "NSSet.m"
        return declaration(cmd, path, sel)

    with ThreadPoolExecutor(int(os.getenv("JOBS", "8"))) as pool:
        data = {"v": 0, "sites": sites, "prototypes": dict(zip(names, pool.map(lookup, names)))}
        (directory / "audit.json").write_text(json.dumps(data, sort_keys=True) + "\n")
        offline(data)
        jobs = [("baseline", p) for p in paths]
        jobs += [(v, p) for v in ("fixed", "revert") for p in patches]
        results = dict(zip(jobs, pool.map(compile_one, jobs)))
    rows = ["source\tbaseline\tpatched\trevert_one"]
    for name in paths:
        before = results["baseline", name]
        rows.append("\t".join([name, before, results.get(("fixed", name), before),
                               results.get(("revert", name), "-")]))
    report = "\n".join(rows) + "\n"
    (directory / "results.tsv").write_text(report)
    totals(report, data)
    require(data == json.loads(Path("audit.json").read_text()), "AST or call inventory changed")
    require(report == Path("results.tsv").read_text(), "compile results changed")


if __name__ == "__main__":
    if len(sys.argv) == 3:
        full(*map(Path, sys.argv[1:]))
    else:
        data = json.loads(Path("audit.json").read_text())
        offline(data)
        print("Recorded results:")
        totals(Path("results.tsv").read_text(), data)
