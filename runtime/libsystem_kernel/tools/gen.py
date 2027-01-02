#!/usr/bin/env python3
# L04 generator: facts/xnu-l04.json -> libsystem_kernel sources. Apache-2.0, original code.
"""Generate the libsystem_kernel stubs from recorded facts.

  python3 -I tools/gen.py OUTDIR [--mutant NAME]

Writes OUTDIR/bsd.S, mach.S, mig.c, mig_unsupported.S, sweep.h and table.json. Every number,
name and message id comes from facts/xnu-l04.json (L04's record of the XNU tag A02 pinned);
the overlap with A02's spec/arm64/facts.json is cross-checked and any disagreement stops the
build. Nothing here is copied from Apple's sources: the stub shapes are A02's settled ABI
facts and the MIG client is written from the message layout described in README.md.

Mutants (negative controls, used by tools/mutants.py) change one generated detail each.
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = os.path.dirname(os.path.dirname(HERE))
FACTS = os.path.join(HERE, "facts/xnu-l04.json")
A02 = os.path.join(ROOT, "spec/arm64/facts.json")

MUTANTS = {
    "pipe_order": "swap the read and write descriptors",
    "fork_child": "return the parent PID in the child",
    "clock_x2": "the two-argument gettimeofday wrapper leaks x2 into the raw syscall",
    "no_carry": "write's stub drops the carry branch (returns raw errno as a value)",
    "wrong_nr": "getpid's stub loads 21 instead of its recorded number",
    "mach_sign": "task_self_trap's stub loads +28 instead of -28",
    "carry_inverted": "close's stub branches to cerror on carry clear (b.lo)",
    "mig_id": "task_info's request carries id 3404",
    "mig_reply_id": "host_info accepts any reply id",
    "errno_in_slot": "src/errno.S stores errno into TSD slot 1 itself, not through its int* (L04-1)",
}

# Hand-written Libsyscall stubs (libsyscall/custom/__<name>.s) whose extra behaviour we do not
# reproduce yet: they trap as T0 UNSUPPORTED instead of pretending to be plain calls.
CUSTOM_UNSUPPORTED = {
    "vfork": "returns a child flag in x1 that the stub folds into x0",
    "syscall": "variadic indirect call; arguments come from the stack on Apple arm64",
    "ptrace": "the stub clears errno before the call",
}
# Custom stubs that are a plain trap on arm64 as far as the recorded facts say.
CUSTOM_PLAIN = {"getpid", "lseek", "kdebug_trace_string", "sigaltstack", "thread_selfid",
                "thread_selfusage", "sigreturn", "fork", "pipe"}

# Tirol naming choices for the arm64 machine-dependent traps (Apple reads the commpage).
MACHDEP_NAMES = {"MACH_ARM_TRAP_ABSTIME": "_mach_absolute_time",
                 "MACH_ARM_TRAP_CONTTIME": "_mach_continuous_time"}

SCALAR = {"MACH_MSG_TYPE_INTEGER_32": 4, "MACH_MSG_TYPE_BOOLEAN": 4, "MACH_MSG_TYPE_PORT_NAME": 4,
          "MACH_MSG_TYPE_INTEGER_64": 8, "MACH_MSG_TYPE_INTEGER_8": 1, "MACH_MSG_TYPE_BYTE": 1,
          "MACH_MSG_TYPE_CHAR": 1, "MACH_MSG_TYPE_INTEGER_16": 2}
PORTS = ["MACH_MSG_TYPE_COPY_SEND", "MACH_MSG_TYPE_MOVE_SEND", "MACH_MSG_TYPE_MAKE_SEND",
         "MACH_MSG_TYPE_MAKE_SEND_ONCE", "MACH_MSG_TYPE_MOVE_SEND_ONCE", "MACH_MSG_TYPE_MOVE_RECEIVE"]
MAX_MSG = 16384  # larger messages would need stack probes; such routines trap as unsupported


class Unsupported(Exception):
    pass


def die(msg):
    raise SystemExit("gen.py: " + msg)


# -- A02 cross-check --------------------------------------------------------------------------
def a02_check(f):
    a = {x["key"]: x["value"] for x in json.load(open(A02))["facts"]}
    bsd = {r["nr"]: r for r in f["bsd"]}
    mach = {r["nr"]: r for r in f["mach"]}
    checks = [
        (a["bsd.svc_imm"], "0x80"), (a["bsd.nr_reg"], "x16"), (a["bsd.cf_mask"], "0x20000000"),
        (a["bsd.error_flag"], "C=1, x0=errno, x1=0"),
        (a["lib.stub_shape"], "mov x16,#n; svc #0x80; b.cc ok; bl cerror"),
        (a["mach.index"], "-x16"), (a["mach.return"], "x0=kern_return_t or port name, no carry"),
    ]
    for got, want in checks:
        if got != want:
            die("A02 fact changed: %r != %r; review the stub shape" % (got, want))
    for key, nr in (("bsd.nr.exit", 1), ("bsd.nr.write", 4), ("bsd.nr.getpid", 20)):
        name = key.split(".")[-1]
        if a[key] != nr or bsd[nr]["name"] != name:
            die("A02 %s=%r but facts row %d is %r" % (key, a[key], nr, bsd[nr]["name"]))
    if bsd[a["bsd.nr.old_creat"]]["impl"] != "enosys" or bsd[a["bsd.nr.reserved63"]]["impl"] != "nosys":
        die("A02 enosys/nosys slots disagree with the facts")
    for key, name in (("mach.nr.mach_reply_port", "mach_reply_port"),
                      ("mach.nr.thread_self_trap", "thread_self_trap"),
                      ("mach.nr.task_self_trap", "task_self_trap"),
                      ("mach.nr.host_self_trap", "host_self_trap"),
                      ("mach.nr.mach_msg_trap", "mach_msg_trap"),
                      ("mach.nr.mach_msg2_trap", "mach_msg2_trap")):
        if mach[a[key]]["name"] != name:
            die("A02 %s=%r but facts say %r" % (key, a[key], mach[a[key]]["name"]))
    if mach[-30]["impl"] != "invalid" or a["mach.nr.slot30"] != "kern_invalid":
        die("A02 slot -30 disagrees")
    if a["mach.nr.abstime"] != -3 or not any(r["name"] == "MACH_ARM_TRAP_ABSTIME" and r["nr"] == -3
                                             for r in f["mach"]):
        die("A02 abstime disagrees")
    return a


# -- BSD and Mach symbol tables ---------------------------------------------------------------
def bsd_table(f):
    """Libsyscall's naming rules, applied to the recorded rows (see README: Naming)."""
    ls = f["libsyscall"]
    custom, cancel = set(ls["custom_stubs"]), set(ls["cancelable"])
    syms = {}
    for r in f["bsd"]:
        if r["impl"] != "real":
            continue
        name = r["name"][4:] if r["name"].startswith("sys_") else r["name"]
        private = r["no_stub"]
        asm = ("___" if private else "_") + name
        aliases = []
        if name in custom and not private:
            aliases.append(asm)
            asm = "__" + asm
            private = True
        # The public Darwin call has the same two pointer arguments as
        # selector 142. Keep the private spelling for existing clients.
        if name == "gethostuuid":
            aliases.append("_gethostuuid")
        if name in syms:
            die("duplicate BSD name %s" % name)
        syms[name] = {"nr": r["nr"], "asm": asm, "private": private, "aliases": aliases,
                      "cerror": "_cerror" if name in cancel or name in ("sigreturn", "fork", "pipe") else "_cerror_nocancel",
                      "custom": name in custom, "excepted": False}
    by_asm = {s["asm"]: k for k, s in syms.items()}
    for al in ls["aliases"]:
        if al["target"] is None:
            continue
        hit = []
        for k, s in syms.items():
            if s["private"]:
                ok = s["asm"] == al["target"]
            else:
                t = al["target"][2:] if al["target"].startswith("__") else al["target"]
                ok = s["asm"] in (t, al["target"])
            if ok:
                hit.append(k)
        if not hit:
            continue  # the map names a call this tag does not have
        for k in hit:
            if al["alias"] in syms[k]["aliases"]:
                die("duplicate alias %s" % al["alias"])
            syms[k]["aliases"].append(al["alias"])
        if al["alias"] in by_asm:  # an alias took over a first-class symbol: no stub for it
            syms[by_asm[al["alias"]]]["excepted"] = True
    out = {}
    for k, s in sorted(syms.items()):
        if s["excepted"]:
            if s["aliases"]:
                die("%s is replaced by an alias but has aliases of its own" % k)
            continue
        if k in CUSTOM_UNSUPPORTED:
            s["kind"] = "unsupported"
        elif s["custom"] and k != "gettimeofday" and k not in CUSTOM_PLAIN:
            die("custom stub %s has no policy in gen.py" % k)
        else:
            s["kind"] = "stub"
        out[k] = s
    return out


def mach_table(f):
    real = {r["nr"]: r for r in f["mach"] if r["impl"] == "real"}
    invalid = {r["nr"] for r in f["mach"] if r["impl"] == "invalid"}
    out = {}
    for u in f["user_traps"]:
        if u["nr"] not in real and u["nr"] not in invalid:
            die("user trap %s %d is not in syscall_sw.c" % (u["name"], u["nr"]))
        out["_" + u["name"]] = {"nr": u["nr"], "kernel": real[u["nr"]]["name"] if u["nr"] in real
                                else "kern_invalid"}
    for r in f["mach"]:
        if r["impl"] == "machdep":
            sym = MACHDEP_NAMES.get(r["name"])
            if sym:
                out[sym] = {"nr": r["nr"], "kernel": r["name"]}
    return out


# -- MIG ----------------------------------------------------------------------------------------
def resolve(types, consts, t, depth=0):
    """Reduce a recorded MIG type to one of: scalar, port, fixed, var. Raise Unsupported."""
    if depth > 20:
        raise Unsupported("type loop")
    if isinstance(t, str):
        if t in SCALAR:
            return {"k": "scalar", "size": SCALAR[t]}
        if t in PORTS:
            return {"k": "port", "disp": consts[t]["value"]}
        if t in types:
            return resolve(types, consts, types[t], depth + 1)
        raise Unsupported("type " + t)
    k = t["kind"]
    if k == "name":
        return resolve(types, consts, t["name"], depth + 1)
    if k in ("array", "struct"):
        e = resolve(types, consts, t["of"], depth + 1)
        if e["k"] == "fixed":
            esize = e["size"]
        elif e["k"] == "scalar":
            esize = e["size"]
        else:
            raise Unsupported("array of " + e["k"])
        if t["max"] is None:
            raise Unsupported("unbounded array")
        if t.get("var"):
            if k == "struct":
                raise Unsupported("variable struct")
            return {"k": "var", "elem": esize, "max": t["max"]}
        return {"k": "fixed", "size": esize * t["max"]}
    raise Unsupported(k)


def pad4(n):
    return (n + 3) & ~3


def mig_plan(f, r):
    types, consts = f["mig_types"], f["consts"]
    if r["kind"] != "routine":
        raise Unsupported(r["kind"])
    args = []
    space = r["name"] == "mach_port_space_info"
    if space and [(a["dir"], a["name"], a["type"]) for a in r["args"]] != [
            ("in", "space", "ipc_space_read_t"), ("out", "space_info", "ipc_info_space_t"),
            ("out", "table_info", "ipc_info_name_array_t"),
            ("out", "tree_info", "ipc_info_tree_name_array_t")]:
        raise Unsupported("IPC space result shape")
    for a in r["args"]:
        if a["dir"] not in ("in", "out", "inout"):
            raise Unsupported("dir " + a["dir"])
        flags = set(a["flags"]) - {"CountInOut"}
        if flags:
            raise Unsupported("flag " + ",".join(sorted(flags)))
        if space and a["name"] in ("table_info", "tree_info"):
            elem, width = ("ipc_info_name_t", 28) if a["name"] == "table_info" else ("ipc_info_tree_name_t", 36)
            if (types[a["type"]] != {"kind": "array", "max": None, "var": True,
                                     "of": {"kind": "name", "name": elem}}
                    or resolve(types, consts, elem) != {"k": "fixed", "size": width}):
                raise Unsupported("IPC space array shape")
            ty = {"k": "names"}
        elif r["name"] == "mach_port_get_set_status" and a["type"] == "mach_port_name_array_t":
            # A single out-of-line name array with an inline count (LP64).
            if (a["dir"] != "out" or a["name"] != "members" or len(r["args"]) != 3
                    or types[a["type"]] != {"kind": "array", "max": None, "var": True,
                                            "of": {"kind": "name", "name": "mach_port_name_t"}}
                    or resolve(types, consts, "mach_port_name_t") != {"k": "scalar", "size": 4}):
                raise Unsupported("port set result shape")
            ty = {"k": "names"}
        else:
            ty = resolve(types, consts, a["type"])
        if "CountInOut" in a["flags"] and not (a["dir"] == "out" and ty["k"] == "var"):
            raise Unsupported("CountInOut on " + ty["k"])
        if ty["k"] == "port" and a["dir"] != "in" and ty["disp"] not in (
                consts["MACH_MSG_TYPE_COPY_SEND"]["value"], consts["MACH_MSG_TYPE_MOVE_SEND"]["value"],
                consts["MACH_MSG_TYPE_MOVE_SEND_ONCE"]["value"]):
            raise Unsupported("out port disposition")
        if ty["k"] == "port" and a["dir"] == "inout":
            raise Unsupported("inout port")
        args.append({"name": a["name"], "dir": a["dir"], "ty": ty, "cio": "CountInOut" in a["flags"]})
    if not args or args[0]["dir"] != "in" or args[0]["ty"]["k"] != "port":
        raise Unsupported("first argument is not a request port")
    req_ports = [x for x in args[1:] if x["dir"] == "in" and x["ty"]["k"] == "port"]
    rep_ports = [x for x in args if x["dir"] == "out" and x["ty"]["k"] == "port"]
    req_max = 24 + (4 + 12 * len(req_ports) if req_ports else 0) + 8
    rep_max = 24 + (4 + 12 * len(rep_ports) if rep_ports else 0) + 8 + (0 if rep_ports else 4)
    for x in args[1:]:
        t = x["ty"]
        if t["k"] == "port":
            continue
        if t["k"] == "names":
            rep_max = 28 + 16 + 8 + 4  # header and body, OOL, NDR, count
            continue
        size = {"scalar": lambda: pad4(t["size"]), "fixed": lambda: pad4(t["size"]),
                "var": lambda: 4 + pad4(t["elem"] * t["max"])}[t["k"]]()
        if x["dir"] in ("in", "inout"):
            req_max += size
        if x["dir"] == "out" and x["cio"]:
            req_max += 4
        if x["dir"] in ("out", "inout"):
            rep_max += size
    if space:
        if args[1]["ty"] != {"k": "fixed", "size": 24}:
            raise Unsupported("IPC space header shape")
        req_max, rep_max = 24, 100  # header only, two descriptors + NDR + six words + counts
    if max(req_max, rep_max) + 68 > MAX_MSG:
        raise Unsupported("message larger than %d bytes" % MAX_MSG)
    return {"args": args, "req_ports": req_ports, "rep_ports": rep_ports,
            "req_max": req_max, "rep_max": rep_max}


CTYPE = {1: "u8", 2: "u16", 4: "u32", 8: "u64"}


def c_params(plan):
    ps = []
    for x in plan["args"]:
        t, n, d = x["ty"], "a_" + x["name"], x["dir"]
        if t["k"] == "port":
            ps.append("u32 " + n if d == "in" else "u32 *" + n)
        elif t["k"] == "scalar":
            ps.append(("%s " if d == "in" else "%s *") % CTYPE[t["size"]] + n)
        elif t["k"] == "names":
            ps.extend(["u32 **" + n, "u32 *" + n + "Cnt"])
        elif t["k"] == "fixed":
            ps.append(("const void *" if d == "in" else "void *") + n)
        else:
            ps.append(("const void *" if d == "in" else "void *") + n)
            ps.append(("u32 " if d == "in" else "u32 *") + n + "Cnt")
    return ps


def gen_routine(name, mid, plan, consts, mutant):
    C = lambda k: consts[k]["value"]
    L = []
    w = L.append
    args = plan["args"]
    req_id = mid - 1 if (mutant == "mig_id" and name == "task_info") else mid
    w("kern_return_t %s(%s) {" % (name, ", ".join(c_params(plan))))
    w("  u8 m[%d] __attribute__((aligned(8)));" % (pad4(max(plan["req_max"], plan["rep_max"] + 68)) + 8 & ~7))
    w("  u32 o, n, size, bits;")
    w("  kern_return_t kr;")
    w("  mach_port_t reply = mig_get_reply_port();")
    for x in args[1:]:  # count checks before anything is sent
        if x["ty"]["k"] == "var" and x["dir"] in ("in", "inout"):
            src = "a_%sCnt" % x["name"] if x["dir"] == "in" else "*a_%sCnt" % x["name"]
            w("  if (%s > %du) return %d; /* MIG_ARRAY_TOO_LARGE */" % (src, x["ty"]["max"], C("MIG_ARRAY_TOO_LARGE")))
    remote = args[0]["ty"]["disp"]
    bits = remote | (C("MACH_MSG_TYPE_MAKE_SEND_ONCE") << 8)
    if plan["req_ports"]:
        bits |= C("MACH_MSGH_BITS_COMPLEX")
    w("  p32(m, 0, 0x%xu);" % bits)
    w("  p32(m, 8, a_%s);" % args[0]["name"])
    w("  p32(m, 12, reply);")
    w("  p32(m, 16, 0);")
    w("  p32(m, 20, %d);" % req_id)
    o = 24
    if plan["req_ports"]:
        w("  p32(m, 24, %d);" % len(plan["req_ports"]))
        o = 28
        for x in plan["req_ports"]:
            w("  p32(m, %d, a_%s); p32(m, %d, 0); p32(m, %d, 0x%xu);" % (
                o, x["name"], o + 4, o + 8, (x["ty"]["disp"] << 16) | (C("MACH_MSG_PORT_DESCRIPTOR") << 24)))
            o += 12
    # NDR record: mig_vers, if_vers, reserved1, mig_encoding, int_rep, char_rep, float_rep,
    # reserved2 (one byte each); only int_rep is non-zero.
    if name != "mach_port_space_info":
        w("  p32(m, %d, 0); p32(m, %d, %d); /* NDR record */" % (o, o + 4, C("NDR_INT_LITTLE_ENDIAN")))
    w("  o = %d;" % (o if name == "mach_port_space_info" else o + 8))
    for x in args[1:]:
        t, n = x["ty"], "a_" + x["name"]
        if x["dir"] == "out":
            if x["cio"]:
                w("  p32(m, o, *%sCnt < %du ? *%sCnt : %du); o += 4;" % (n, t["max"], n, t["max"]))
            continue
        if t["k"] == "port":
            continue
        v = n if x["dir"] == "in" else "*" + n
        if t["k"] == "scalar":
            w("  p%d(m, o, %s); o += %d;" % (t["size"] * 8, v, pad4(t["size"])))
        elif t["k"] == "fixed":
            w("  cpy(m + o, %s, %d); o += %d;" % (n, t["size"], pad4(t["size"])))
        else:
            cnt = n + "Cnt" if x["dir"] == "in" else "*" + n + "Cnt"
            w("  n = %s; p32(m, o, n); o += 4;" % cnt)
            w("  cpy(m + o, %s, n * %d); o += pad4(n * %d);" % (n, t["elem"], t["elem"]))
    # MIG leaves msgh_size to the kernel (it takes send_size); L04 writes it so the request
    # bytes are fully defined instead of carrying stale stack contents.
    w("  p32(m, 4, o);")
    w("  kr = mach_msg((mach_msg_header_t *)m, 0x%x, o, %d, reply, 0, 0);" % (
        C("MACH_SEND_MSG") | C("MACH_RCV_MSG"), plan["rep_max"] + 8))
    w("  if (kr != 0) {")
    w("    if ((kr & 0xffffc000u) == 0x10004000u) mig_dealloc_reply_port(reply);")
    w("    return kr;")
    w("  }")
    if not (mutant == "mig_reply_id" and name == "host_info"):
        w("  if (g32(m, 20) != %d) return g32(m, 20) == %d ? %d : %d;" % (
            mid + 100, C("MACH_NOTIFY_SEND_ONCE"), C("MIG_SERVER_DIED"), C("MIG_REPLY_MISMATCH")))
    w("  bits = g32(m, 0); size = g32(m, 4);")
    TE = C("MIG_TYPE_ERROR")
    if name == "mach_port_space_info":
        w("  if (!(bits & 0x%xu)) return (size == 36 && g32(m, 32)) ? (kern_return_t)g32(m, 32) : %d;" %
          (C("MACH_MSGH_BITS_COMPLEX"), TE))
        w("  if (size != 100 || g32(m, 24) != 2 || g32(m, 60) || g32(m, 64) != %d) return %d;" %
          (C("NDR_INT_LITTLE_ENDIAN"), TE))
        for offset, width, count in [(28, 28, 92), (44, 36, 96)]:
            w("  { u64 addr = g64(m, %d); n = g32(m, %d);" % (offset, count))
            w("    if (m[%d] != %d || (u64)n * %d != g32(m, %d) || (!addr != !n) || (addr & 3) ||" %
              (offset + 11, C("MACH_MSG_OOL_DESCRIPTOR"), width, offset + 12))
            w("        addr >= (1ul << 47) || (u64)n * %d > (1ul << 47) - addr) return %d; }" % (width, TE))
        w("  for (n = 0; n < 24; ++n) ((u8 *)a_space_info)[n] = m[68+n];")
        w("  *a_table_info = (u32 *)g64(m, 28); *a_table_infoCnt = g32(m, 92);")
        w("  *a_tree_info = (u32 *)g64(m, 44); *a_tree_infoCnt = g32(m, 96); return 0;")
        w("}")
        return "\n".join(L)
    if args[-1]["ty"]["k"] == "names":
        w("  if (!(bits & 0x%xu)) return (size == 36 && g32(m, 32)) ? (kern_return_t)g32(m, 32) : %d;" %
          (C("MACH_MSGH_BITS_COMPLEX"), TE))
        w("  if (size != 56 || g32(m, 24) != 1 || m[39] != %d || g32(m, 44) || g32(m, 48) != %d) return %d;" %
          (C("MACH_MSG_OOL_DESCRIPTOR"), C("NDR_INT_LITTLE_ENDIAN"), TE))
        w("  u64 addr = g64(m, 28); n = g32(m, 52);")
        w("  if ((u64)n * 4 != g32(m, 40) || (!addr != !n) || (addr & 3) ||")
        w("      addr >= (1ul << 47) || (u64)n * 4 > (1ul << 47) - addr) return %d;" % TE)
        w("  *a_members = (u32 *)addr; *a_membersCnt = n; return 0;")
        w("}")
        return "\n".join(L)

    if plan["rep_ports"]:
        nd = len(plan["rep_ports"])
        w("  if (!(bits & 0x%xu)) return (size == 36 && g32(m, 32) != 0) ? (kern_return_t)g32(m, 32) : %d;" % (
            C("MACH_MSGH_BITS_COMPLEX"), TE))
        w("  if (size < %d || g32(m, 24) != %d) return %d;" % (28 + 12 * nd + 8, nd, TE))
        for i in range(nd):
            w("  if (m[%d] != %d) return %d;" % (28 + 12 * i + 11, C("MACH_MSG_PORT_DESCRIPTOR"), TE))
        start = 28 + 12 * nd + 8
    else:
        w("  if (bits & 0x%xu) return %d;" % (C("MACH_MSGH_BITS_COMPLEX"), TE))
        w("  if (size == 36 && g32(m, 32) != 0) return (kern_return_t)g32(m, 32);")
        start = 36
    # pass 1: walk the reply layout and check every count and the total size
    w("  o = %d;" % start)
    outs = [x for x in args if x["dir"] in ("out", "inout") and x["ty"]["k"] != "port"]
    for x in outs:
        t = x["ty"]
        if t["k"] == "var":
            w("  if (o + 4 > size) return %d;" % TE)
            w("  n = g32(m, o); if (n > %du) return %d; o += 4 + pad4(n * %d);" % (t["max"], TE, t["elem"]))
        else:
            w("  o += %d;" % pad4(t["size"]))
    w("  if (o != size) return %d;" % TE)
    if not plan["rep_ports"]:
        w("  if (g32(m, 32) != 0) return (kern_return_t)g32(m, 32);")
    # pass 2: copy out
    w("  kr = 0;")
    for i, x in enumerate(plan["rep_ports"]):
        w("  *a_%s = g32(m, %d);" % (x["name"], 28 + 12 * i))
    w("  o = %d;" % start)
    for x in outs:
        t, n = x["ty"], "a_" + x["name"]
        if t["k"] == "scalar":
            w("  *%s = g%d(m, o); o += %d;" % (n, t["size"] * 8, pad4(t["size"])))
        elif t["k"] == "fixed":
            w("  cpy(%s, m + o, %d); o += %d;" % (n, t["size"], pad4(t["size"])))
        else:
            w("  n = g32(m, o); o += 4;")
            if x["cio"]:
                w("  if (n > *%sCnt) { cpy(%s, m + o, *%sCnt * %d); *%sCnt = n; return %d; }" % (
                    n, n, n, t["elem"], n, C("MIG_ARRAY_TOO_LARGE")))
            w("  cpy(%s, m + o, n * %d); *%sCnt = n; o += pad4(n * %d);" % (n, t["elem"], n, t["elem"]))
    w("  return kr;")
    w("}")
    return "\n".join(L) + "\n"


def sweep_args(plan):
    """Arguments for the guest sweep: port 0x103, scalars 0, buffers from scratch, counts 0."""
    out = []
    for x in plan["args"]:
        t, d = x["ty"], x["dir"]
        if t["k"] in ("port", "scalar"):
            out.append("0x103" if (t["k"] == "port" and d == "in") else ("0" if d == "in" else "(void *)scratch"))
        else:
            out.append("(void *)scratch")
            if t["k"] in ("var", "names"):
                out.append("0" if d == "in" else "(u32 *)cnt")
    return out


# -- assembly -----------------------------------------------------------------------------------
def q(sym):
    return '"%s"' % sym if "$" in sym else sym


def movx16(nr):
    """Load x16 the way A02's decoder reads it back: movz for >= 0, movn for < 0."""
    if 0 <= nr <= 0xFFFF:
        return "movz x16, #%d" % nr
    if -0x10000 <= nr < 0:
        return "movn x16, #%d" % (-nr - 1)
    die("number %d does not fit one move" % nr)


def gen_bsd(table, mutant):
    L = ["// generated by tools/gen.py from facts/xnu-l04.json; do not edit", ".text", ".p2align 2", ""]
    for name, s in table.items():
        nr = s["nr"]
        if mutant == "wrong_nr" and name == "getpid":
            nr = 21
        syms = [s["asm"]] + s["aliases"]
        for y in syms:
            L.append(".globl %s" % q(y))
        L.append(".p2align 2")
        for y in syms:
            L.append("%s:" % q(y))
        # The two-argument arm64 entry never requests an absolute counter.
        if name == "gettimeofday" and mutant != "clock_x2":
            L.append("  movz x2, #0")
        if name == "pipe":
            L.append("  mov x9, x0")
        L.append("  " + movx16(nr))
        if s["kind"] == "unsupported":
            L += ["  brk #0x4c04", "  ret", ""]
            continue
        L.append("  svc #0x80")
        if name == "exit":
            L += ["  brk #0xc04", ""]
            continue
        if not (mutant == "no_carry" and name == "write"):
            cond = "b.lo" if (mutant == "carry_inverted" and name == "close") else "b.hs"
            L.append("  %s L%s" % (cond, s["cerror"]))
        if name == "pipe":
            pair = "w1, w0" if mutant == "pipe_order" else "w0, w1"
            L += ["  stp %s, [x9]" % pair, "  movz x0, #0"]
        if name == "fork" and mutant != "fork_child":
            # L04 getpid always traps, so there is no PID cache to invalidate.
            L += ["  cmp x1, #0", "  csel x0, x0, xzr, eq"]
        L += ["  ret", ""]
    # Mach-O has no conditional-branch relocation to another symbol, so each error branch
    # lands on a local trampoline that jumps to the shared tail in src/errno.S.
    L += ["// error tails", ".p2align 2", "L_cerror:", "  b _cerror",
          "L_cerror_nocancel:", "  b _cerror_nocancel", ""]
    return "\n".join(L) + "\n"


def gen_mach(table, mutant):
    L = ["// generated by tools/gen.py from facts/xnu-l04.json; do not edit", ".text", ".p2align 2", ""]
    for sym, m in sorted(table.items()):
        nr = m["nr"]
        if mutant == "mach_sign" and sym == "_task_self_trap":
            nr = -nr
        L += [".globl %s" % sym, ".p2align 2", "%s:" % sym, "  " + movx16(nr), "  svc #0x80", "  ret", ""]
    return "\n".join(L) + "\n"


def main():
    if len(sys.argv) < 2:
        die("usage: gen.py OUTDIR [--mutant NAME]")
    outdir = sys.argv[1]
    mutant = None
    if "--mutant" in sys.argv:
        mutant = sys.argv[sys.argv.index("--mutant") + 1]
        if mutant not in MUTANTS:
            die("unknown mutant " + mutant)
    f = json.load(open(FACTS))
    a02_check(f)
    bsd = bsd_table(f)
    mach = mach_table(f)
    consts = f["consts"]
    mig_c = ["/* generated by tools/gen.py from facts/xnu-l04.json; do not edit */",
             '#include "mig_support.h"', ""]
    mig_u = ["// generated by tools/gen.py: MIG routines whose shape L04 does not generate yet",
             ".text", ""]
    sweep = ["/* generated by tools/gen.py: one typed call per generated MIG routine */"]
    mig = {}
    for sub, m in sorted(f["mig"].items()):
        for r in m["routines"]:
            sym = "_" + r["name"]
            try:
                plan = mig_plan(f, r)
            except Unsupported as e:
                mig[sym] = {"id": r["id"], "subsystem": sub, "kind": "unsupported", "why": str(e)}
                mig_u += [".globl %s" % sym, ".p2align 2", "%s:" % sym, "  movz x16, #%d" % r["id"],
                          "  brk #0x4c05", "  ret", ""]
                continue
            mig[sym] = {"id": r["id"], "subsystem": sub, "kind": "routine",
                        "req_max": plan["req_max"], "rep_max": plan["rep_max"]}
            mig_c.append(gen_routine(r["name"], r["id"], plan, consts, mutant))
            sweep.append("static kern_return_t sw_%s(void) { return %s(%s); }" % (
                r["name"], r["name"], ", ".join(sweep_args(plan))))
            sweep.append("kern_return_t %s(%s);" % (r["name"], ", ".join(c_params(plan))))
    # declarations must precede use: reorder to prototype, then caller
    protos = [x for x in sweep[1:] if not x.startswith("static")]
    callers = [x for x in sweep[1:] if x.startswith("static")]
    rows = ['  {sw_%s, %d, "%s"},' % (s[1:], v["id"], s[1:]) for s, v in sorted(mig.items())
            if v["kind"] == "routine"]
    sweep = [sweep[0]] + protos + callers + ["static const struct sweep_row sweep[] = {"] + rows + ["};",
             "#define SWEEP_ROWS %d" % len(rows)]
    names = {}
    for kind, syms in (("bsd", [y for s in bsd.values() for y in [s["asm"]] + s["aliases"]]),
                       ("mach", list(mach)), ("mig", list(mig)),
                       ("proc", ["_proc_listallpids", "_proc_pidinfo", "_proc_pidpath"]),
                       ("support", ["_cerror", "_cerror_nocancel", "___error", "_mach_msg",
                                    "___libkernel_voucher_init", "_voucher_mach_msg_set",
                                    "_voucher_mach_msg_adopt", "_voucher_mach_msg_revert",
                                    "_mach_msg_overwrite", "_mig_get_reply_port",
                                    "_mig_put_reply_port", "_mig_dealloc_reply_port"])):
        for y in syms:
            if y in names:
                die("symbol %s from %s clashes with %s" % (y, kind, names[y]))
            names[y] = kind
    table = {
        "v": 0, "facts": "facts/xnu-l04.json", "mutant": mutant,
        "bsd": {s["asm"]: {"nr": s["nr"], "name": k, "kind": s["kind"], "aliases": s["aliases"],
                           "cerror": s["cerror"]} for k, s in bsd.items()},
        "mach": mach, "mig": mig, "exports": sorted(names),
    }
    os.makedirs(outdir, exist_ok=True)
    for fn, text in (("bsd.S", gen_bsd(bsd, mutant)), ("mach.S", gen_mach(mach, mutant)),
                     ("mig.c", "\n".join(mig_c)), ("mig_unsupported.S", "\n".join(mig_u) + "\n"),
                     ("sweep.h", "\n".join(sweep) + "\n"),
                     ("table.json", json.dumps(table, indent=1, sort_keys=True) + "\n")):
        with open(os.path.join(outdir, fn), "w") as fh:
            fh.write(text)
    nmig = sum(1 for v in mig.values() if v["kind"] == "routine")
    print("gen: %d exports: %d bsd stubs (+%d aliases), %d mach traps, %d/%d mig routines generated" % (
        len(names), len(bsd), sum(len(s["aliases"]) for s in bsd.values()), len(mach), nmig, len(mig)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
