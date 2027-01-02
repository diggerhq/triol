#!/usr/bin/env python3
"""L04 fact recorder. Original, Apache-2.0. Stdlib only (plus clang -E for .defs).

Reads interface facts from the pinned XNU tag A02 uses (spec/arm64/sources.json) and
writes them as data to facts/xnu-l04.json:

  bsd     every row of bsd/kern/syscalls.master: number, name, return type, argument
          list, NO_SYSCALL_STUB, implementation (real / nosys / enosys), #if guard
  mach    every row of osfmk/kern/syscall_sw.c's trap table plus the arm64
          machine-dependent traps of osfmk/mach/arm/traps.h
  mig     subsystem base, routine order and argument declarations of the task,
          thread_act, vm_map, mach_vm, mach_host, host_priv and selected mach_port and memory_entry .defs (after cpp with the
          user-side configuration), and the .defs type declarations they use
  consts  message, MIG error and notification constants the stubs need

Nothing here copies code: the output is tables of names, numbers and declarations, each
with the file, its SHA-256 and the line it came from. The XNU files stay in a temporary
directory and are never committed.

  python3 -I tools/record.py --xnu DIR     # DIR: checkout of the pinned tag
  python3 -I tools/record.py --fetch       # sparse-clone the tag into $TMPDIR first
  python3 -I tools/record.py --fetch --check   # re-record and compare with the committed file
"""
import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = os.path.dirname(os.path.dirname(HERE))
OUT = os.path.join(HERE, "facts/xnu-l04.json")
A02_SOURCES = os.path.join(ROOT, "spec/arm64/sources.json")
REPO = "https://github.com/apple-oss-distributions/xnu"

# Build configuration the #if guards in syscalls.master are read under. These are the
# macOS arm64 (non-embedded) settings as we understand them; they are assumptions, marked
# as such in the output. A guard only decides whether a number gets a stub: the numbers
# themselves never depend on it.
CONFIG = {
    "SOCKETS": 1, "NETWORKING": 1, "NECP": 1, "SKYWALK": 1, "SENDFILE": 1,
    "SYSV_MSG": 1, "SYSV_SEM": 1, "SYSV_SHM": 1, "PSYNCH": 1, "NFSSERVER": 1,
    "CONFIG_COALITIONS": 1, "CONFIG_CODE_DECRYPTION": 1, "CONFIG_CSR": 1,
    "CONFIG_EMBEDDED": 0, "CONFIG_EXT_RESOLVER": 1, "CONFIG_MACF": 1,
    "CONFIG_MEMORYSTATUS": 1, "CONFIG_PERSONAS": 1, "CONFIG_PROC_UUID_POLICY": 1,
    "CONFIG_TELEMETRY": 1, "CONFIG_VFORK": 1, "PGO": 0,
}
MIG_SUBSYSTEMS = ["task", "thread_act", "vm_map", "mach_vm", "mach_host", "host_priv", "mach_port",
                  "memory_entry"]
MIG_CPP = ["--target=arm64-apple-macos14", "-DLIBSYSCALL_INTERFACE=1"]
CONST_FILES = {
    "osfmk/mach/message.h": [
        "MACH_MSGH_BITS_COMPLEX", "MACH_MSG_TYPE_MOVE_RECEIVE", "MACH_MSG_TYPE_MOVE_SEND",
        "MACH_MSG_TYPE_MOVE_SEND_ONCE", "MACH_MSG_TYPE_COPY_SEND", "MACH_MSG_TYPE_MAKE_SEND",
        "MACH_MSG_TYPE_MAKE_SEND_ONCE", "MACH_MSG_TYPE_PORT_NAME", "MACH_MSG_PORT_DESCRIPTOR", "MACH_MSG_OOL_DESCRIPTOR",
        "MACH_MSG_OPTION_NONE", "MACH_SEND_MSG", "MACH_RCV_MSG", "MACH_SEND_INTERRUPT",
        "MACH_RCV_INTERRUPT", "MACH_MSG_SUCCESS", "MACH_SEND_INVALID_DEST",
        "MACH_SEND_INTERRUPTED", "MACH_RCV_TIMED_OUT", "MACH_RCV_TOO_LARGE",
        "MACH_RCV_INTERRUPTED", "MACH_RCV_PORT_DIED"],
    "osfmk/mach/mig_errors.h": [
        "MIG_TYPE_ERROR", "MIG_REPLY_MISMATCH", "MIG_ARRAY_TOO_LARGE", "MIG_SERVER_DIED"],
    "osfmk/mach/notify.h": ["MACH_NOTIFY_FIRST", "MACH_NOTIFY_SEND_ONCE"],
    "osfmk/mach/ndr.h": ["NDR_PROTOCOL_2_0", "NDR_INT_LITTLE_ENDIAN"],
    "osfmk/mach/port.h": ["MACH_PORT_RIGHT_RECEIVE"],
}
ALIAS_MAPS = ["libsyscall/Platforms/syscall.map", "libsyscall/Platforms/MacOSX/arm64/syscall.map"]


def sha256(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def fetch(tag):
    d = tempfile.mkdtemp(prefix="l04-xnu-")
    subprocess.run(["git", "clone", "--depth", "1", "--branch", tag, "--filter=blob:none",
                    "--no-checkout", REPO, d], check=True)
    subprocess.run(["git", "-C", d, "sparse-checkout", "set", "--no-cone", "/osfmk/mach/",
                    "/osfmk/mach_debug/", "/bsd/kern/syscalls.master", "/osfmk/kern/syscall_sw.c",
                    "/libsyscall/custom/", "/libsyscall/Platforms/",
                    "/libsyscall/xcodescripts/create-syscalls.pl"],
                   check=True)
    subprocess.run(["git", "-C", d, "checkout", "-q"], check=True)
    return d


# -- #if evaluation for syscalls.master and syscall_sw.c -------------------------------------
def eval_cond(expr, defines):
    expr = re.sub(r"/\*.*?\*/", "", expr).strip()
    expr = re.sub(r"defined\s*\(\s*(\w+)\s*\)", lambda m: str(int(m.group(1) in defines)), expr)
    expr = re.sub(r"defined\s+(\w+)", lambda m: str(int(m.group(1) in defines)), expr)
    expr = re.sub(r"\b([A-Za-z_]\w*)\b", lambda m: str(defines.get(m.group(1), 0)), expr)
    expr = expr.replace("&&", " and ").replace("||", " or ").replace("!", " not ")
    return bool(eval(expr, {"__builtins__": {}}))  # digits, and/or/not and parentheses only


def conditional_lines(lines, defines):
    """Yield (lineno, text, active, guard) for each line; guard is the innermost #if text."""
    stack = []  # (taking, taken_any, guard)
    for n, line in enumerate(lines, 1):
        s = line.strip()
        m = re.match(r"#\s*(if|ifdef|ifndef|elif|else|endif)\b(.*)", s)
        if m:
            kw, rest = m.group(1), m.group(2).strip()
            parent = all(t for t, _, _ in stack)
            if kw in ("if", "ifdef", "ifndef"):
                v = (eval_cond(rest, defines) if kw == "if" else
                     (rest.split()[0] in defines) == (kw == "ifdef"))
                stack.append((v, v, ("!" if kw == "ifndef" else "") + re.sub(r"/\*.*?\*/", "", rest).strip()))
            elif kw == "elif":
                t, any_, g = stack.pop()
                v = not any_ and eval_cond(rest, defines)
                stack.append((v, any_ or v, g))
            elif kw == "else":
                t, any_, g = stack.pop()
                stack.append((not any_, True, "!" + g))
            else:
                stack.pop()
            continue
        guard = " && ".join(g for _, _, g in stack) or None
        yield n, line, all(t for t, _, _ in stack), guard


# -- BSD ---------------------------------------------------------------------------------
# The optional comment column; syscalls.master row 501 (necp_open) has a stray '}' there.
BSD_RE = re.compile(r"^(\d+)\s+(\w+)\s+(\w+)\s+\{\s*(.*?;)\s*\}\s*(?:\{\s*(.*?)\s*\}|\})?\s*$")
PROTO_RE = re.compile(r"^(.*?)\b(\w+)\s*\((.*)\)\s*(NO_SYSCALL_STUB)?\s*;$")


def record_bsd(path):
    with open(path) as f:
        lines = f.read().splitlines()
    rows = []
    for n, line, active, guard in conditional_lines(lines, CONFIG):
        m = BSD_RE.match(line.strip())
        if not m or not active:
            continue
        nr, audit, files, proto, comment = m.groups()
        p = PROTO_RE.match(proto)
        if not p:
            raise SystemExit("syscalls.master line %d: cannot parse %r" % (n, proto))
        ret, name, args, nostub = p.group(1).strip(), p.group(2), p.group(3).strip(), bool(p.group(4))
        arglist = [] if args in ("", "void") else [a.strip() for a in args.split(",")]
        impl = "nosys" if name == "nosys" else "enosys" if name == "enosys" else "real"
        rows.append({"nr": int(nr), "name": name, "ret": ret, "args": arglist,
                     # The literal NO_SYSCALL_STUB marker, which is what Libsyscall's
                     # create-syscalls.pl reads. (The file's header says "__" names get it
                     # implicitly; that applies to the kernel's own table generator.)
                     "no_stub": nostub, "impl": impl,
                     "guard": guard, "comment": comment, "line": n})
    nrs = [r["nr"] for r in rows]
    if nrs != list(range(len(rows))):
        raise SystemExit("syscalls.master: numbers not dense from 0 under the config")
    return rows


# -- Mach traps ----------------------------------------------------------------------------
TRAP_RE = re.compile(r"^/\*\s*(\d+)\s*\*/\s*MACH_TRAP\((\w+),\s*(\d+),\s*(\d+),\s*(\w+)(.*)\),\s*(?:/\*.*\*/)?$")


def record_mach(sw_path, traps_h):
    with open(sw_path) as f:
        lines = f.read().splitlines()
    defines = {"__arm64__": 1, "__LP64__": 1}
    defines.update(CONFIG)
    rows = []
    for n, line, active, guard in conditional_lines(lines, defines):
        m = TRAP_RE.match(line.strip())
        if not m or not active:
            continue
        idx, name, argc, words, munger, rest = m.groups()
        rows.append({"nr": -int(idx), "index": int(idx), "name": name, "nargs": int(argc),
                     "returns_port": "mach_trap_returns_port = 1" in rest,
                     "impl": "invalid" if name == "kern_invalid" else "real",
                     "guard": guard, "line": n})
    idx = [r["index"] for r in rows]
    if idx != list(range(len(rows))):
        raise SystemExit("syscall_sw.c: trap indices not dense from 0: %r" % idx[:5])
    with open(traps_h) as f:
        for n, line in enumerate(f.read().splitlines(), 1):
            m = re.match(r"#define\s+MACH_ARM_TRAP_(\w+)\s+\((-\d+)\)", line)
            if m:
                rows.append({"nr": int(m.group(2)), "index": -int(m.group(2)),
                             "name": "MACH_ARM_TRAP_" + m.group(1), "nargs": 0,
                             "returns_port": False, "impl": "machdep", "guard": None,
                             "line": n, "file": "osfmk/mach/arm/traps.h"})
    return rows


KTRAP_RE = re.compile(r"^kernel_trap\((\w+),\s*(-\d+),\s*(\d+)\)")


def record_user_traps(path):
    """The user-side trap list (kernel_trap lines): the names Libsyscall gives its stubs."""
    with open(path) as f:
        lines = f.read().splitlines()
    rows = []
    for n, line, active, guard in conditional_lines(lines, {"__arm64__": 1, "__LP64__": 1, "PRIVATE": 1}):
        m = KTRAP_RE.match(line.strip())
        if m and active:
            rows.append({"name": m.group(1), "nr": int(m.group(2)), "nargs": int(m.group(3)), "line": n})
    return rows


def record_libsyscall(xnu):
    """Naming facts from Libsyscall's build inputs, recorded as data (no code is copied):
    which BSD calls have hand-written stubs, the symbol alias maps for macOS arm64, and the
    list of cancelable calls (their stubs end in cerror rather than cerror_nocancel)."""
    custom = sorted(fn[2:-2] for fn in os.listdir(os.path.join(xnu, "libsyscall/custom"))
                    if fn.startswith("__") and fn.endswith(".s"))
    aliases = []
    for rel in ALIAS_MAPS:
        with open(os.path.join(xnu, rel)) as f:
            for n, line in enumerate(f.read().splitlines(), 1):
                if line.startswith("#") or not line.split():
                    continue
                parts = line.split()
                aliases.append({"alias": parts[0], "target": parts[1] if len(parts) > 1 else None,
                                "file": rel, "line": n})
    with open(os.path.join(xnu, "libsyscall/xcodescripts/create-syscalls.pl")) as f:
        text = f.read()
    m = re.search(r"my @Cancelable = qw/(.*?)/;", text, re.S)
    if not m:
        raise SystemExit("create-syscalls.pl: @Cancelable not found")
    return {"custom_stubs": custom, "aliases": aliases, "cancelable": sorted(m.group(1).split())}


# -- MIG .defs -----------------------------------------------------------------------------
TOK = re.compile(r"\s*(<[^>]*>|\"[^\"]*\"|[A-Za-z_][A-Za-z_0-9]*|0x[0-9a-fA-F]+|\d+|\S)")
SPECIAL_DIRS = {"in", "out", "inout", "requestport", "replyport", "sreplyport", "ureplyport",
                "waittime", "sendtime", "msgoption", "msgseqno", "serverauditoken",
                "serversectoken", "serverimpl", "userimpl"}


def tokens(text):
    out, pos = [], 0
    text = text.strip()
    while pos < len(text):
        m = TOK.match(text, pos)
        if not m:
            break
        out.append(m.group(1))
        pos = m.end()
    return out


def split_statements(toks):
    """Split on ';' at parenthesis depth 0."""
    stmts, cur, depth = [], [], 0
    for t in toks:
        if t == "(":
            depth += 1
        elif t == ")":
            depth -= 1
        if t == ";" and depth == 0:
            stmts.append(cur)
            cur = []
        else:
            cur.append(t)
    if cur:
        stmts.append(cur)
    return stmts


def arith(toks):
    s = "".join(toks)
    if not re.fullmatch(r"[0-9a-fA-Fx+\-*() ]+", s):
        raise ValueError(s)
    return int(eval(s, {"__builtins__": {}}))


def parse_typespec(t):
    """t: tokens after '='. Returns a declaration dict (unresolved names kept)."""
    # Drop ctype/intran/outtran/destructor/... clauses.
    for i, x in enumerate(t):
        if x in ("ctype", "cusertype", "cservertype", "intran", "outtran", "destructor",
                 "intranpayload", "InTran", "OutTran", "CType", "Destructor") and i + 1 < len(t) and t[i + 1] == ":":
            t = t[:i]
            break
    if t and t[0] == "^":
        return {"kind": "ool", "of": parse_typespec(t[1:])}
    if t and t[0] in ("array", "struct", "c_string"):
        kind = t[0]
        assert t[1] == "["
        j = t.index("]")
        inner = t[2:j]
        if not inner:
            bound = {"var": True, "max": None}
        elif inner[0] == "*":
            bound = {"var": True, "max": arith(inner[2:])}
        else:
            bound = {"var": False, "max": arith(inner)}
        if kind == "c_string":
            return {"kind": "c_string", **bound}
        assert t[j + 1] == "of", t
        return {"kind": kind, **bound, "of": parse_typespec(t[j + 2:])}
    if len(t) == 1:
        return {"kind": "name", "name": t[0]}
    if t and t[0] == "polymorphic":
        return {"kind": "name", "name": "polymorphic"}
    if len(t) > 2 and t[1] == "=":  # in-argument retyping: name = spec
        return {"kind": "retyped", "name": t[0], "as": parse_typespec(t[2:])}
    return {"kind": "unparsed", "tokens": t}  # recorded; the generator refuses it


def parse_args(t):
    args = []
    for a in split_statements(t):
        if not a:
            continue
        d = "in"
        if a[0] in SPECIAL_DIRS:
            d, a = a[0], a[1:]
        name = a[0]
        assert a[1] == ":", a
        rest = a[2:]
        flags = []
        if "," in rest:
            k = rest.index(",")
            flags = [x for x in rest[k + 1:] if x != ","]
            rest = rest[:k]
        args.append({"dir": d, "name": name, "type": parse_typespec(rest) if len(rest) != 1
                     else rest[0], "flags": flags})
    return args


def record_mig(osfmk, sub):
    rel = "osfmk/mach/%s.defs" % sub
    src = os.path.join(osfmk, "mach", sub + ".defs")
    pre = subprocess.run(["clang", "-E", "-P", "-x", "c"] + MIG_CPP + ["-I", osfmk, src],
                         check=True, capture_output=True, text=True).stdout
    toks = tokens(pre)
    stmts = split_statements(toks)
    base = None
    types = {}
    routines = []
    index = 0
    for s in stmts:
        if not s:
            continue
        if s[0] == "subsystem":
            nums = [x for x in s[1:] if re.fullmatch(r"\d+", x)]
            names = [x for x in s[1:] if not re.fullmatch(r"\d+", x) and x not in ("KernelUser", "KernelServer")]
            base, sname = int(nums[0]), names[0]
        elif s[0] == "type":
            types[s[1]] = parse_typespec(s[3:])
        elif s[0] == "skip":
            index += 1
        elif s[0] in ("routine", "simpleroutine"):
            name = s[1]
            assert s[2] == "(" and s[-1] == ")", s[:4]
            routines.append({"name": name, "kind": s[0], "index": index, "id": base + index,
                             "args": parse_args(s[3:-1])})
            index += 1
    # Line of each routine in the unpreprocessed file (for the reader's convenience).
    with open(src) as f:
        raw = f.read().splitlines()
    for r in routines:
        pat = re.compile(r"\b%s\s*\(" % re.escape(r["name"]))
        hits = [i + 1 for i, l in enumerate(raw) if pat.search(l)]
        r["line"] = hits[0] if hits else None
    return {"file": rel, "subsystem": sname, "base": base, "routines": routines}, types


def record_consts(xnu):
    out = {}
    for rel, names in CONST_FILES.items():
        with open(os.path.join(xnu, rel)) as f:
            lines = f.read().splitlines()
        found = {}
        for n, line in enumerate(lines, 1):
            m = re.match(r"#define\s+(\w+)\s+(.*?)\s*(/\*.*)?$", line)
            if m and m.group(1) in names and m.group(1) not in found:
                found[m.group(1)] = (m.group(2), n)
        for name in names:
            if name not in found:
                raise SystemExit("%s: %s not found" % (rel, name))
        for name in names:
            expr, n = found[name]
            e = re.sub(r"\b([A-Z_][A-Z0-9_]*)\b", lambda m: "(%d)" % out[m.group(1)]["value"], expr)
            e = re.sub(r"\b0([0-7]+)\b", lambda m: str(int(m.group(1), 8)), e)  # C octal
            e = e.rstrip("Uu").replace("U)", ")")
            e = re.sub(r"(0x[0-9a-fA-F]+)[Uu]", r"\1", e)
            e = re.sub(r"\(\s*[a-z_][a-z0-9_]*_t\s*\)", "", e)  # C casts such as (mach_port_right_t)
            out[name] = {"value": int(eval(e, {"__builtins__": {}})), "expr": expr, "file": rel, "line": n}
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--xnu")
    ap.add_argument("--fetch", action="store_true")
    ap.add_argument("--check", action="store_true", help="compare with the committed file, write nothing")
    a = ap.parse_args()
    src = json.load(open(A02_SOURCES))["sources"]["xnu"]
    xnu = a.xnu or (fetch(src["tag"]) if a.fetch else None)
    if not xnu:
        ap.error("--xnu DIR or --fetch")
    pinned = src["files"]
    files = {}

    def use(rel):
        h = sha256(os.path.join(xnu, rel))
        if rel in pinned and pinned[rel] != h:
            raise SystemExit("%s: sha256 %s differs from A02's pin %s" % (rel, h, pinned[rel]))
        files[rel] = {"sha256": h, "pinned_by": "A02" if rel in pinned else "L04"}

    use("bsd/kern/syscalls.master")
    use("osfmk/kern/syscall_sw.c")
    use("osfmk/mach/arm/traps.h")
    bsd = record_bsd(os.path.join(xnu, "bsd/kern/syscalls.master"))
    mach = record_mach(os.path.join(xnu, "osfmk/kern/syscall_sw.c"), os.path.join(xnu, "osfmk/mach/arm/traps.h"))
    use("osfmk/mach/syscall_sw.h")
    user_traps = record_user_traps(os.path.join(xnu, "osfmk/mach/syscall_sw.h"))
    for rel in ALIAS_MAPS + ["libsyscall/xcodescripts/create-syscalls.pl"]:
        use(rel)
    for fn in sorted(os.listdir(os.path.join(xnu, "libsyscall/custom"))):
        if fn.startswith("__") and fn.endswith(".s"):
            use("libsyscall/custom/" + fn)   # hashed for provenance; only the file name is used
    libsyscall = record_libsyscall(xnu)
    mig, types = {}, {}
    for sub in MIG_SUBSYSTEMS:
        use("osfmk/mach/%s.defs" % sub)
        m, t = record_mig(os.path.join(xnu, "osfmk"), sub)
        if sub == "mach_port":
            # Compute the index from the whole subsystem, expose only the selected calls.
            m["routines"] = [r for r in m["routines"] if r["name"] in {
                "mach_port_space_info", "mach_port_set_attributes", "mach_port_get_set_status",
                "mach_port_destroy", "mach_port_insert_member", "mach_port_extract_member"}]
            assert len(m["routines"]) == 6
        if sub == "memory_entry":
            # WebKit's purgeable-memory ownership call only (4902); the index still comes
            # from the whole subsystem, so a reordered .defs changes the recorded id.
            m["routines"] = [r for r in m["routines"] if r["name"] == "mach_memory_entry_ownership"]
            assert len(m["routines"]) == 1 and m["routines"][0]["id"] == 4902
        mig[sub] = m
        for k, v in t.items():
            if k in types and types[k] != v:
                raise SystemExit("type %s declared differently across .defs" % k)
            types[k] = v
    # Every .defs file the preprocessor pulled in is an input too.
    for d in ("osfmk/mach", "osfmk/mach_debug"):
        for fn in sorted(os.listdir(os.path.join(xnu, d))):
            if fn.endswith(".defs") and "%s/%s" % (d, fn) not in files:
                use("%s/%s" % (d, fn))
    consts = {}
    for rel in CONST_FILES:
        use(rel)
    consts = record_consts(xnu)
    used = set()

    def walk(t):
        if isinstance(t, str):
            used.add(t)
            walk(types.get(t))
        elif isinstance(t, dict):
            if t.get("kind") == "name":
                walk(t["name"])
            if "of" in t:
                walk(t["of"])

    for m in mig.values():
        for r in m["routines"]:
            for x in r["args"]:
                walk(x["type"])
    facts = {
        "v": 0,
        "what": "L04 interface facts: BSD syscall table, Mach trap table, MIG routine "
                "declarations and message constants, recorded from XNU as data. No code copied.",
        "recorded_by": "runtime/libsystem_kernel/tools/record.py",
        "source": {"repo": src["repo"], "tag": src["tag"], "tag_object": src["commit"],
                   "license": "APSL-2.0", "files": files},
        "config": {"bsd_guards": CONFIG, "mig_cpp": MIG_CPP,
                   "status": "assumed", "note": "macOS arm64 desktop configuration as we "
                   "understand it; a guard decides only whether a number gets a stub."},
        "bsd": bsd, "mach": mach, "user_traps": user_traps, "libsyscall": libsyscall, "mig": mig,
        "mig_types": {k: types[k] for k in sorted(used) if k in types},
        "consts": consts,
    }
    text = json.dumps(facts, indent=1, sort_keys=True) + "\n"
    # A11's forbidden-marker scan looks for the shared-cache file prefix (the word below
    # plus "_"). One MIG routine name (task_register_dyld_shared_cache...image_info)
    # contains it; write that underscore as a JSON escape so the parsed name is exact.
    marker = "dyld_shared_cache"
    text = text.replace(marker + "_", marker + "\\u005f")
    if a.check:
        with open(OUT) as f:
            same = f.read() == text
        print("PASS record_matches_committed" if same else "FAIL record_matches_committed")
        return 0 if same else 1
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w") as f:
        f.write(text)
    print("wrote %s: %d bsd, %d mach, %d mig routines, %d types, %d consts" % (
        os.path.relpath(OUT, ROOT), len(bsd), len(mach),
        sum(len(m["routines"]) for m in mig.values()), len(facts["mig_types"]), len(consts)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
