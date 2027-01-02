#!/usr/bin/env python3
"""Generate libs-base config.h + GSConfig.h and libs-gui config.h for
arm64-apple-macosx11 from answers.json, A02 facts and compile-only probes.

Usage: gen.py SRC WORK OUT [--record]
  SRC   fetch.sh directory (libs-base, libs-gui, objc4, darling)
  WORK  scratch directory
  OUT   receives GNUstepBase/config.h, GNUstepBase/GSConfig.h,
        GNUstepGUI/config.h, GNUstepGUI/GSVersion.h, cflags.json and answers.tsv (one row per answer, with source)
  --record  write observed probe values into answers.json as expect (bootstrap only)

Fails if a template question has no answer, an answer is unused, a probe
disagrees with its recorded expect, or an A02 check disagrees with a probe.
"""
import concurrent.futures as cf, json, os, re, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import a02, env

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TEMPLATES = {
    "gsconfig": ("libs-base", "Headers/GNUstepBase/GSConfig.h.in", "GNUstepBase/GSConfig.h"),
    "base": ("libs-base", "Headers/GNUstepBase/config.h.in", "GNUstepBase/config.h"),
    "gui": ("libs-gui", "Headers/Additions/GNUstepGUI/config.h.in", "GNUstepGUI/config.h"),
    "guiversion": ("libs-gui", "Headers/Additions/GNUstepGUI/GSVersion.h.in", "GNUstepGUI/GSVersion.h"),
}
SUBST = ("gsconfig", "guiversion")  # @VAR@ templates; the rest are autoheader #undef templates
PROBE_KINDS = ("const", "header", "decl", "member", "type")


def prologue(ans, name, lang="c"):
    hs = ans["prologue"].get(name or "default")
    if hs is None:
        raise SystemExit("unknown prologue %r" % name)
    return "\n".join("#if __has_include(<%s>)\n#include <%s>\n#endif" % (h, h) for h in hs)


def bool_probe(a, ans, flags, work):
    k = [x for x in PROBE_KINDS if x in a][0]
    lang = a.get("lang", "c")
    if k == "header":
        text = prologue(ans, "default") + "\n#include <%s>\n" % a["header"]
    elif k == "decl":
        text = prologue(ans, a.get("prologue")) + "\nvoid *gsq_p(void) { return (void *)&%s; }\n" % a["decl"]
    elif k == "member":
        t, m = a["member"].split("|")
        text = prologue(ans, a.get("prologue")) + "\nint gsq_m(void) { static %s x; return (int)sizeof(x.%s); }\n" % (t, m)
    elif k == "type":
        text = prologue(ans, a.get("prologue")) + "\nint gsq_t = (int)sizeof(%s);\n" % a["type"]
    ok, _ = env.compile_text(text, lang, flags, work)
    return ok


def main():
    src, work, out = sys.argv[1:4]
    record = "--record" in sys.argv[4:]
    os.makedirs(work, exist_ok=True)
    ans = json.load(open(os.path.join(HERE, "answers.json")))
    flags = sum(env.base_flags(src, work), [])
    facts = a02.derived()
    errors = []

    # Questions each template asks.
    asked = {}
    for sec, (repo, tin, _) in TEMPLATES.items():
        text = open(os.path.join(src, repo, tin)).read()
        if sec in SUBST:
            asked[sec] = sorted(set(re.findall(r"@([A-Za-z_][A-Za-z0-9_]*)@", text)))
        else:
            asked[sec] = sorted(set(re.findall(r"^#undef\s+(\S+)", text, re.M)))
        have = set(ans[sec])
        for q in asked[sec]:
            if q not in have:
                errors.append("%s: no answer for %s" % (sec, q))
        for q in have - set(asked[sec]):
            errors.append("%s: answer %s not asked by the template" % (sec, q))

    # Resolve probes: constants batched per (prologue, lang), the rest one compile each.
    res = {}
    batches = {}
    jobs = []
    for sec in TEMPLATES:
        for q, a in ans[sec].items():
            if "const" in a:
                batches.setdefault((a.get("prologue", "default"), a.get("lang", "c")), []).append((sec, q))
            elif any(k in a for k in PROBE_KINDS):
                jobs.append((sec, q))
    for (pro, lang), items in batches.items():
        vals = env.eval_constants(sorted({ans[s][q]["const"] for s, q in items}), prologue(ans, pro), flags, work, lang)
        for s, q in items:
            res[(s, q)] = vals[ans[s][q]["const"]]
    with cf.ThreadPoolExecutor(16) as ex:
        for (s, q), ok in zip(jobs, ex.map(lambda j: bool_probe(ans[j[0]][j[1]], ans, flags, work), jobs)):
            res[(s, q)] = ok

    rows = []
    values = {}

    def resolve_set(sec, q, a):
        if not a.get("src"):
            errors.append("%s: %s has no src" % (sec, q))
        return a["set"], "table", a.get("src", "")

    def resolve(sec, q, depth=0):
        a = ans[sec][q]
        if "same" in a:
            v, kind, cite = resolve(sec, a["same"], depth + 1)
            return v, kind, "same as %s (%s)" % (a["same"], cite)
        if "set" in a:
            return resolve_set(sec, q, a)
        if "a02" in a:
            v, cite = facts[a["a02"]]
            return a["map"][v], "a02", cite
        k = [x for x in PROBE_KINDS if x in a][0]
        v = res[(sec, q)]
        desc = "%s %s" % (k, a[k]) + (" [%s]" % a["prologue"] if a.get("prologue") else "")
        if record:
            a["expect"] = v
        elif "expect" not in a:
            errors.append("%s: %s probe has no recorded expect (observed %r)" % (sec, q, v))
        elif a["expect"] != v:
            errors.append("%s: %s probe %s gave %r, table records %r" % (sec, q, desc, v, a["expect"]))
        if "a02_check" in a:
            fv, fc = facts[a["a02_check"]]
            if fv != v:
                errors.append("%s: %s probe %r contradicts A02 (%s)" % (sec, q, v, fc))
            desc += "; matches " + fc
        return v, "probe", "compile-only probe: " + desc

    for sec in TEMPLATES:
        for q in asked[sec]:
            if q in ans[sec]:
                v, kind, cite = resolve(sec, q)
                values[(sec, q)] = v
                rows.append((sec, q, json.dumps(v), kind, cite))
    # Compiler defines that select configure's runtime branch (configure puts them in OBJCFLAGS).
    cflags = []
    for q, a in sorted(ans.get("cflags", {}).items()):
        v, kind, cite = resolve_set("cflags", q, a)
        cflags.append("-D%s=%s" % (q, v))
        rows.append(("cflags", q, json.dumps(v), kind, cite))
    if errors:
        print("\n".join(errors), file=sys.stderr)
        raise SystemExit(1)
    if record:
        with open(os.path.join(HERE, "answers.json"), "w") as f:
            s = json.dumps(ans, indent=1)
            s = re.sub(r'\{\n\s+("(?:set|header|decl|const|member|type|same|a02)".*?)\n\s+\}',
                       lambda m: "{" + re.sub(r"\n\s+", " ", m.group(1)) + "}", s, flags=re.S)
            f.write(s + "\n")

    def gsval(v):
        return str(int(v)) if isinstance(v, bool) else str(v)

    for sec, (repo, tin, tout) in TEMPLATES.items():
        text = open(os.path.join(src, repo, tin)).read()
        if sec in SUBST:
            text = re.sub(r"@([A-Za-z_][A-Za-z0-9_]*)@", lambda m: gsval(values[(sec, m.group(1))]), text)
        else:
            def sub(m):
                v = values[(sec, m.group(1))]
                if v is None or v is False or (v == 0 and re.match(r"(HAVE|USE)_", m.group(1))):
                    return "/* #undef %s */" % m.group(1)
                return "#define %s %s" % (m.group(1), 1 if v is True else v)
            text = re.sub(r"^#undef\s+(\S+)[ \t]*$", sub, text, flags=re.M)
        p = os.path.join(out, tout)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as f:
            f.write("/* Generated by research/gnustep-config/tools/gen.py for %s; see answers.tsv. */\n" % env.TARGET + text)
    with open(os.path.join(out, "cflags.json"), "w") as f:
        json.dump(cflags, f)
        f.write("\n")
    with open(os.path.join(out, "answers.tsv"), "w") as f:
        f.write("# section\tname\tvalue\tbasis\tsource\n")
        for r in rows:
            f.write("\t".join(r) + "\n")
    print("answered %d questions (%s)" % (len(rows), ", ".join("%s %d" % (k, sum(1 for r in rows if r[3] == k)) for k in ("a02", "probe", "table"))))


if __name__ == "__main__":
    main()
