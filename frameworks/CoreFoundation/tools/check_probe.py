"""Check the probe's Mach-O import list.

args: VECTOR CF_SOURCE_DIR NM_UNDEFINED_FILE
- the undefined symbols of probe.o must equal vectors/probe-imports.json;
- every CF symbol (_CF*, _kCF*, ___CF*) must have a definition in the pinned
  CF source dir (lexical match: a definition line without a trailing ';', an
  initialised variable, a CONST_STRING_DECL, or a linker alias
  "-alias,<target>,<symbol>" in a CMakeLists.txt); the rest must be libSystem's.
"""
import json, os, re, sys

LIBSYSTEM = {"_printf", "___stack_chk_fail", "___stack_chk_guard"}

vec, root, nmfile = sys.argv[1:4]
want = json.load(open(vec))["undefined_symbols"]
got = [l.strip() for l in open(nmfile) if l.strip()]
bad = []
if sorted(got) != sorted(want):
    bad.append(f"imports differ from vector: +{sorted(set(got)-set(want))} -{sorted(set(want)-set(got))}")
src = []
aliases = set()
for d, _, fs in os.walk(root):
    if "/.git" in d:
        continue
    for f in fs:
        fp = os.path.join(d, f)
        if not os.path.isfile(fp):
            continue
        if f.endswith((".c", ".m")):
            src.append(open(fp, encoding="utf-8", errors="replace").read())
        elif f == "CMakeLists.txt":
            t = open(fp, encoding="utf-8", errors="replace").read()
            aliases.update(re.findall(r"-alias,([A-Za-z0-9_$\\]+),([A-Za-z0-9_$]+)", t))
alias_syms = {a for _, a in aliases}
text = "\n".join(src)
for sym in got:
    if sym in LIBSYSTEM:
        continue
    name = sym[1:]
    if not re.match(r"(CF|kCF|__CF)", name):
        bad.append(f"{sym}: neither CF nor known libSystem")
        continue
    fn = re.compile(r"^[^;\n#]*\b" + re.escape(name) + r"\s*\([^;]*$", re.M)
    var = re.compile(r"\b" + re.escape(name) + r"(\s*\[[^\]]*\])?\s*=", re.M)
    cs = re.compile(r"^\s*CONST_STRING_DECL\(" + re.escape(name) + r"\s*,", re.M)
    if not (fn.search(text) or var.search(text) or cs.search(text) or sym in alias_syms):
        bad.append(f"{sym}: no definition in upstream CF")
for b in bad:
    print("R03 probe imports: " + b)
if bad:
    print("R03 probe imports: FAIL")
    sys.exit(1)
print(f"R03 probe imports: PASS ({len(got)} symbols, {len(got)-len(LIBSYSTEM & set(got))} CF)")
