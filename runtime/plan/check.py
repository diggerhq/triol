#!/usr/bin/env python3
"""A12 check: regenerate fixtures, pin their hashes, cross-check against llvm-objdump,
and compare the planner CLI's v=0 JSON with vectors/v0.json. A12-1 adds the TLV record:
llvm-objdump's sections, descriptor words and binds must give the same record as the plan,
for the TLV fixtures and for the untouched jq 1.8.2 binary.

Usage: python3 -I check.py [--update-hashes-report]   (run from anywhere)
Env: TPLAN (path to the tplan binary; default target/debug/tplan),
     JQ (path of the untouched jq-macos-arm64 1.8.2; check.sh fetches it, see README),
     TIROL_PLAN_NO_JQ=1 reports the jq case as SKIPPED instead of failing when JQ is unset,
     LLVM_OBJDUMP (default llvm-objdump). A missing llvm-objdump is a FAIL unless
     TIROL_PLAN_NO_LLVM=1, which prints the cross-check as SKIPPED.
Exit 0 only if every check passed.
"""

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "target", "fixtures")
TPLAN = os.environ.get("TPLAN", os.path.join(HERE, "target", "debug", "tplan"))
OBJDUMP = os.environ.get("LLVM_OBJDUMP", "llvm-objdump")

failures = []


def check(cond, msg):
    print(("PASS " if cond else "FAIL ") + msg)
    if not cond:
        failures.append(msg)


def store_args(case, manifest):
    args = ["--main", manifest["main"]]
    for e in manifest["cases"][case]:
        args += ["--image", "%s=%s" % (e["install"], os.path.join(OUT, case, e["file"]))]
    return args


def tplan(args):
    p = subprocess.run([TPLAN] + args, capture_output=True, text=True)
    return p.returncode, json.loads(p.stdout)


def llvm_fixups(path, base):
    """(addr, kind, symbol, addend) from llvm-objdump, unslid."""
    out = set()
    for flag, kind in (("--rebase", "rebase"), ("--bind", "bind"), ("--lazy-bind", "bind")):
        p = subprocess.run([OBJDUMP, "--macho", flag, path], capture_output=True, text=True)
        if p.returncode != 0:
            return None, p.stderr.strip()
        for line in p.stdout.splitlines():
            f = line.split()
            if len(f) < 4 or not f[2].startswith("0x"):
                continue
            addr = int(f[2], 16)
            if kind == "rebase":
                out.add((addr, "rebase", "", 0))
            elif flag == "--bind":
                out.add((addr, "bind", f[6], int(f[4])))
            else:
                out.add((addr, "bind", f[4], 0))
    return out, None


def llvm_chained(path):
    p = subprocess.run([OBJDUMP, "--macho", "--dyld-info", path], capture_output=True, text=True)
    if p.returncode != 0:
        return None, p.stderr.strip()
    out = set()
    for line in p.stdout.splitlines():
        f = line.split()
        if len(f) >= 5 and f[2].startswith("0x") and f[4] in ("bind", "rebase"):
            if f[4] == "rebase":
                out.add((int(f[2], 16), "rebase", "", 0))
            else:
                out.add((int(f[2], 16), "bind", f[7], int(f[5], 16)))
    return out, None


TLV_TYPES = {"S_THREAD_LOCAL_VARIABLES": "vars", "S_THREAD_LOCAL_REGULAR": "data",
             "S_THREAD_LOCAL_ZEROFILL": "bss"}


def llvm_tlv(path, slide, binds):
    """The TLV record as llvm-objdump reads it: section table from --private-headers,
    descriptor words from --full-contents, thunk symbols from `binds` (addr -> symbol).
    Same shape as the plan's "tlv" key (thunk without from/value). None without TLV."""
    p = subprocess.run([OBJDUMP, "--macho", "--private-headers", path], capture_output=True, text=True)
    if p.returncode != 0:
        return "error: " + p.stderr.strip()
    flag = "MH_HAS_TLV_DESCRIPTORS" in p.stdout.split("Load command")[0]
    secs, cur = [], None
    for line in p.stdout.splitlines():
        f = line.split()
        if f == ["Section"]:
            cur = {}
            secs.append(cur)
        elif line.startswith("Load command"):
            cur = None
        elif cur is not None and len(f) >= 2:
            if f[0] in ("sectname", "segname", "type"):
                cur[f[0]] = f[1]
            elif f[0] in ("addr", "size"):
                cur[f[0]] = int(f[1], 16)
            elif f[0] == "align":
                cur["align"] = int(f[1].split("^")[1])
    tl = [x for x in secs if x.get("type") in TLV_TYPES]
    if not tl and not flag:
        return None
    rec = {k: [] for k in ("vars", "data", "bss")}
    for x in tl:
        rec[TLV_TYPES[x["type"]]].append({"section": "%s,%s" % (x["segname"], x["sectname"]),
                                          "va": hex(x["addr"] + slide), "size": hex(x["size"])})
    tmpl = sorted((x for x in tl if x["type"] != "S_THREAD_LOCAL_VARIABLES"), key=lambda x: x["addr"])
    total = 0
    rec["template"] = None
    if tmpl:
        start = tmpl[0]["addr"]
        end = max(x["addr"] + x["size"] for x in tmpl)
        init_end = max([x["addr"] + x["size"] for x in tmpl if x["type"] == "S_THREAD_LOCAL_REGULAR"] + [start])
        total = end - start
        rec["template"] = {"va": hex(start + slide), "init_size": hex(init_end - start), "total_size": hex(total),
                           "align_log2": max(x["align"] for x in tmpl)}
    descs = []
    for x in tl:
        if x["type"] != "S_THREAD_LOCAL_VARIABLES":
            continue
        q = subprocess.run([OBJDUMP, "--macho", "--section=%s,%s" % (x["segname"], x["sectname"]),
                            "--full-contents", path], capture_output=True, text=True)
        words = []  # little-endian u32 values, in address order
        for line in q.stdout.splitlines():
            f = line.split()
            if f and re.fullmatch(r"[0-9a-f]{16}", f[0]):
                words += [int(w, 16) for w in f[1:]]
        words = words[:x["size"] // 4]
        for k in range(x["size"] // 24):
            w = [words[6 * k + 2 * j] | words[6 * k + 2 * j + 1] << 32 for j in range(3)]
            addr = x["addr"] + 24 * k
            descs.append({"addr": hex(addr + slide), "key": w[1], "offset": hex(w[2]), "symbol": binds.get(addr)})
    rec["count"] = len(descs)
    rec["descriptors"] = sorted(descs, key=lambda d: int(d["addr"], 16))
    return rec


def plan_tlv(im):
    """The plan's record in llvm_tlv's shape (key 0 is what the planner requires)."""
    t = im.get("tlv")
    if t is None:
        return None
    t = dict(t)
    t["descriptors"] = [{"addr": d["addr"], "key": 0, "offset": d["offset"], "symbol": d["thunk"]["symbol"]}
                        for d in t["descriptors"]]
    return t


def plan_fixups(plan, image):
    out = set()
    for f in plan["fixups"]:
        if f["image"] != image:
            continue
        if f["kind"] == "rebase":
            out.add((int(f["addr"], 16), "rebase", "", 0))
        else:
            out.add((int(f["addr"], 16), "bind", f["symbol"], None))
    return out


def framework_order(g, run):
    """Reduced Foundation graph. Vary every combination of the four return loads."""
    lib, exe = g["lib"], g["exe"]
    load, up = g["LC_LOAD_DYLIB"], 0x80000023
    base, net, security = "/Foundation", "/CFNetwork", "/Security"
    layout, mobile, auth, token = "/CoreAutoLayout", "/MobileGestalt", "/LocalAuthentication", "/CryptoTokenKit"
    leaves = [(layout, 1, 2), (mobile, 2, 1), (auth, 2, 0), (token, 3, 1)]
    # Stand-ins keep Foundation at ordinal four for the app and at the
    # measured ordinals for each provider. They have no initializers.
    support = ["/A", "/B", "/C"]
    padding = [(load, path) for path in support]
    store = {
        "/bin/tplan": exe(deps=padding + [(load, base)], init_ptrs=0,
                          binds=[("got", 0, 4, "_constraint", False, 0)]),
        base: lib(install=base, deps=[(load, net), (load, layout)], init_ptrs=5,
                  exports={"_constraint": (8, (2, "")), "_base": (0, 0x1000)}),
        net: lib(install=net, deps=[(load, security), (up, base)], init_ptrs=0),
        security: lib(install=security, deps=[(up, base), (load, mobile), (load, auth), (load, token)],
                      init_ptrs=3),
    }
    for path in support:
        store[path] = lib(install=path, init_ptrs=0)
    for mask in range(16):
        for bit, (path, ordinal, count) in enumerate(leaves):
            kind = up if mask & (1 << bit) else load
            store[path] = lib(install=path, deps=padding[:ordinal-1] + [(kind, base)],
                              exports={"_constraint": (0, 0x1000)} if path == layout else {},
                              binds=[("got", 0, ordinal, "_base", False, 0)], init_ptrs=count)
        code, plan = run(store, "--aliases")
        if mask != 15:
            check(code == 2 and plan.get("reason") == "dependency_cycle",
                  f"return loads {mask:04b} retain an initializer cycle")
            continue
        check(code == 0, f"four upward loads permit initialization ({plan.get('reason')})")
        if code:
            return
        paths = [image["path"] for image in plan["images"]]
        order = [paths[entry["image"]] for entry in plan["init_order"]]
        check(sorted(order) == sorted([layout]*2 + [mobile, token] + [security]*3 + [base]*5)
              and order[-5:] == [base]*5 and max(order.index(mobile), order.index(token)) < order.index(security),
              "all 12 constructors scheduled with leaf and umbrella precedence")
        binds = sorted((paths[f["image"]], f["ordinal"], paths[f["from"]], f["symbol"])
                       for f in plan["fixups"] if f["kind"] == "bind")
        expected = [(path, ordinal, base, "_base") for path, ordinal, _ in leaves]
        check(binds == sorted(expected + [("/bin/tplan", 4, layout, "_constraint")]),
              "app retains Foundation ordinal four and resolves through its named layout reexport")
        store[base] = lib(install=base, deps=[(load, net), (load, layout)], init_ptrs=5,
                          exports={"_base": (0, 0x1000)})
        check(run(store, "--aliases")[1].get("reason") == "unresolved_symbol",
              "removing the layout reexport breaks the app binding")


def reexport_cases():
    """An umbrella, a nested re-export and a second provider in ordinal order."""
    import runpy
    from pathlib import Path
    g = runpy.run_path(os.path.join(HERE, "fixtures", "gen.py"))
    lib, exe = g["lib"], g["exe"]
    root, mid, leaf, other = g["LIB"], "/mid", "/leaf", "/other"
    reexport, load = 0x8000001f, g["LC_LOAD_DYLIB"]
    deps = [(reexport, mid), (reexport, other)]
    images = {
        "/bin/tplan": exe(),
        root: lib(deps=deps, exports={"_tp_add": (0, 0x1020)}),
        mid: lib(install=mid, deps=[(reexport, leaf)], exports={}),
        other: lib(install=other),
        leaf: lib(install=leaf),
    }

    def run(store, mode="--reexports", stride=0x200000000):
        args = ([mode] if mode else []) + ["--main", "/bin/tplan"]
        for i, (path, data) in enumerate(store.items()):
            f = Path(OUT) / ("umbrella-%d" % i)
            f.write_bytes(data)
            args += ["--image", f"{path}={f}", "--slide", f"{path}={i * stride:#x}"]
        return tplan(args)

    framework_order(g, run)
    check(run(images, None)[1].get("reason") == "reexport_dylib", "default remains strict")
    for chained in (False, True):
        code, p = run({**images, "/bin/tplan": exe(chained=chained)})
        check(code == 0, "umbrella plan chained=%s %s" % (chained, p.get("reason")))
        if code:
            continue
        binds = {f["symbol"]: f for f in p["fixups"] if f["kind"] == "bind"}
        for sym, src, value in [("_tp_add", 1, 0x200001020), ("_tp_sub", 4, 0x800001010),
                                ("_tp_value", 4, 0x800004108)]:
            f = binds[sym]
            check((f["ordinal"], f["from"], int(f["value"], 16)) == (1, src, value),
                  "original ordinal and final provider for " + sym)
        check(not binds["_tp_maybe"]["resolved"] and int(binds["_tp_maybe"]["value"], 16) == 0,
              "missing weak remains zero")
    for store, reason in [
        ({k: v for k, v in images.items() if k != mid}, "missing_dylib"),
        ({**images, mid: lib(install=other)}, "install_name_mismatch"),
        ({**images, root: lib(deps=[(load, mid), (load, other)], exports={})}, "unresolved_symbol"),
        ({**images, mid: lib(install=mid, deps=[(reexport, root)])}, "dependency_cycle"),
        ({**images, root: lib(deps=deps + [(0x80000023, leaf)])}, "upward_dylib"),
    ]:
        code, p = run(store)
        check(code != 0 and p.get("reason") == reason, "umbrella control %s got %s" % (reason, p.get("reason")))

    # The client imports through ordinal 2. The upward target also imports
    # the client normally, so load order is cyclic but init precedence is not.
    up = 0x80000023
    for chained in (False, True):
        client = lib(deps=[(load, other), (up, mid)], chained=chained,
                     binds=[("got", 0, 2, "_tp_value", False, 8)])
        target = lib(install=mid, deps=[(load, root), (reexport, leaf)], exports={})
        store = {**images, root: client, mid: target}
        for mode in (None, "--reexports"):
            check(run(store, mode)[1].get("reason") == "upward_dylib", "upward requires opt-in")
        code, p = run(store, "--upward")
        check(code == 0, "upward plan chained=%s %s" % (chained, p.get("reason")))
        if code:
            continue
        dep = p["images"][1]["deps"][1]
        check(dep == dict(ordinal=2, kind="upward", path=mid, image=3), "upward dependency ordinal")
        check([i["image"] for i in p["init_order"]] == [2, 1, 4, 3, 0],
              "client before upward target, ordinary children first, each once")
        bind, = [f for f in p["fixups"] if f["kind"] == "bind" and f["image"] == 1]
        check((bind["ordinal"], bind["from"], int(bind["value"], 16)) == (2, 4, 0x800004108),
              "upward bind selects final re-export provider")
    for store, reason in [
        ({**images, root: lib(deps=[(up, "/absent")])}, "missing_dylib"),
        ({**images, root: lib(deps=[(up, mid)]), mid: lib(install=leaf)}, "install_name_mismatch"),
        ({**images, root: lib(deps=[(up, mid)], exports={})}, "unresolved_symbol"),
        ({**images, root: lib(deps=[(up, mid)]), mid: lib(install=mid, deps=[(up, root)])}, "dependency_cycle"),
        ({**images, root: lib(deps=[(load, mid)]), mid: lib(install=mid, deps=[(load, root)])}, "dependency_cycle"),
        ({**images, "/bin/tplan": exe(deps=[(up, root)])}, "upward_dylib"),
    ]:
        code, p = run(store, "--upward")
        check(code != 0 and p.get("reason") == reason, "upward control %s got %s" % (reason, p.get("reason")))


    # Both branches return to root. A constructor on the branch reached
    # after the first back edge must disqualify the entire component.
    def inert(path, edges):
        return lib(install=path, deps=edges, init_ptrs=0)

    edges = [(load, mid), (load, other)]
    group = {**images, root: inert(root, edges),
             mid: inert(mid, [(load, root), (load, leaf)]),
             other: inert(other, [(load, root), (up, mid)])}
    plain = {**group, other: inert(other, [(load, root)])}
    for mode in (None, "--reexports"):
        check(run(plain, mode)[1].get("reason") == "dependency_cycle", "ordinary cycle remains strict")
    for store in (group, plain):
        code, p = run(store, "--upward")
        check(code == 0 and [x["image"] for x in p["init_order"]] == [4, 0],
              "inert cycle retains external initializer before main")
    for store in [
        {**group, other: lib(install=other, deps=[(load, root)])},
        {**group, root: inert(root, edges + [(load, root)])},
        {**group, root: inert(root, edges + [(reexport, mid)])},
        {**group, other: inert(other, []), mid: inert(mid, [(load, root), (up, other)])},
    ]:
        check(run(store, "--upward")[1].get("reason") == "dependency_cycle",
              "reject unsafe cycle")

    # LC_ROUTINES_64 is a dylib initializer VA, preceding section constructors.
    import struct
    def routine(addr=0x1010, module=0, reserved=0, width=72):
        return struct.pack("<II8Q", 0x1a, width, addr, module, 0, 0, 0, 0, 0, reserved)[:width]

    def routines(*commands):
        return {"/bin/tplan": exe(), root: lib(extra_cmds=commands, deps=[(load, mid)]),
                mid: lib(install=mid)}

    good = routines(routine())
    for mode in (None, "--weak"):
        check(run(good, mode)[1].get("reason") == "load_command", "routine requires aliases")
    code, p = run(good, "--aliases")
    check(code == 0 and [(i["image"], int(i["pc"], 16)) for i in p["init_order"]] ==
          [(2, 0x400001008), (1, 0x200001010), (1, 0x200001008), (0, 0x100001008)],
          "routine between dependency and local constructors")
    for bad in [routines(routine(width=64)), routines(routine(), routine()),
                routines(routine(module=1)), routines(routine(reserved=1)),
                routines(routine(0)), routines(routine(0x1002)), routines(routine(0x1040)),
                routines(routine(0x4000)), routines(routine(0xfffffffffffffffc)),
                {**good, "/bin/tplan": exe(extra_cmds=[routine()])}]:
        check(run(bad, "--aliases")[0] != 0, "reject malformed or misplaced routine")
    unsafe = {**plain, root: lib(deps=edges, init_ptrs=0, extra_cmds=[routine()])}
    check(run(unsafe, "--aliases")[1].get("reason") == "dependency_cycle",
          "LC_ROUTINES_64 prevents inert cycle acceptance")

    # Data pointer at offset 0x100 originally rebases to a local weak definition.
    slot = b"@_candidate\0\x51\x71\x80\x02\x90\0"
    weak = dict(g["LIB_EXPORTS"], _candidate=(4, 0x1000))
    client = lib(deps=[(load, mid)], exports=weak, weak_stream=slot)
    for flag, source, value in [(4, 1, 0x200001000), (0, 2, 0x400001010)]:
        provider = lib(install=mid, exports={"_candidate": (flag, 0x1010)})
        store = {"/bin/tplan": exe(), root: client, mid: provider}
        check(run(store, "--upward")[1].get("reason") == "weak_definition_coalescing", "weak requires opt-in")
        code, p = run(store, "--weak")
        check(code == 0, "classic weak rebase overlay")
        if not code:
            f, = [f for f in p["fixups"] if f.get("symbol") == "_candidate"]
            check((f["from"], int(f["value"], 16)) == (source, value), "strong before weak, then load order")
    single = b"@_candidate\0\x51\x71\0\x90"
    pair = single + single + b"\0"
    entry = ("got", 0, 1, "_candidate", False, 0)
    provider = lib(install=mid, exports={"_candidate": (4, 0x1010)})
    def overlay(stream, binds):
        return {"/bin/tplan": exe(), mid: provider,
                root: lib(deps=[(load, mid)], binds=binds, weak_stream=stream)}
    code, p = run(overlay(pair, [entry, entry]), "--weak")
    check(code == 0 and len([f for f in p["fixups"] if f.get("symbol") == "_candidate"]) == 1,
          "repeated exact bind and overlay pairs collapse once")
    for bad in [
        overlay(pair, [entry]), overlay(single + b"\0", [entry, entry]),
        overlay(single + b"\0", []), overlay(single + b"\0\x90", [entry]),
        overlay(single, [entry]), overlay(b"\x11" + single + b"\0", [entry]),
        overlay(b"\x48" + single[1:] + b"\0", [entry]),
        overlay(single + b"@_other\0\x71\0\x90\0", [entry, entry]),
        overlay(single + b"\0", [entry[:-1] + (8,)]),
        {**store, root: lib(exports=weak, weak_stream=slot, rebases_data=[(0, 0x1010)])},
    ]:
        check(run(bad, "--weak")[0] != 0, "reject unverified weak overlay")


    # An MH_BINDS_TO_WEAK executable with chained imports looks up
    # ordinal -3 across the loaded images, independent of weak_import.
    def chained_main(addend=0, optional=False, twolevel=True):
        return exe(chained=True, weak_stream=b"", twolevel=twolevel,
                   binds=[("got", 0, -3, "_candidate", optional, addend)])

    def weak_graph(main, first, second):
        return {"/bin/tplan": main, root: lib(deps=[(load, mid)], exports=first),
                mid: lib(install=mid, exports=second)}
    w1, w2 = {"_candidate": (4, 0x1010)}, {"_candidate": (4, 0x1018)}
    strong = {"_candidate": (0, 0x1020)}
    graph = weak_graph(chained_main(), w1, strong)
    check(run(graph, "--weak")[1].get("reason") == "weak_definition_coalescing",
          "chained executable requires aliases")
    for other_def, source, value in [(w2, 1, 0x200001010), (strong, 2, 0x400001020)]:
        code, plan = run(weak_graph(chained_main(), w1, other_def), "--aliases")
        check(code == 0, "chained weak lookup " + str(plan.get("reason")))
        if not code:
            bind = next(f for f in plan["fixups"] if f["kind"] == "bind")
            check((bind["ordinal"], bind["from"], int(bind["value"], 16)) == (-3, source, value),
                  "chained load order and strong override")
    local = exe(chained=True, weak_stream=b"", exports=w1,
                binds=[("got", 0, -3, "_candidate", False, 0)])
    code, plan = run(weak_graph(local, w2, {}), "--aliases")
    check(code == 0 and any(f.get("ordinal") == -3 and f["from"] == 0
                            and int(f["value"], 16) == 0x100001010 for f in plan["fixups"]),
          "local weak definition precedes later weak exports")
    for bad in [weak_graph(chained_main(), strong, strong),
                weak_graph(chained_main(), {}, {}),
                weak_graph(chained_main(1), w1, w2),
                weak_graph(chained_main(twolevel=False), w1, w2),
                weak_graph(chained_main(), {"_candidate": (0, 0x800000)}, {})]:
        check(run(bad, "--aliases")[0] != 0, "reject unsupported chained weak lookup")
    code, plan = run(weak_graph(chained_main(optional=True), {}, {}), "--aliases")
    check(code == 0 and any(f.get("ordinal") == -3 and not f["resolved"]
                            and int(f["value"], 16) == 0 for f in plan["fixups"]),
          "absent optional chained weak lookup")

    # A chained dylib can both provide and consume a weak definition.
    def dylib_graph(first=w1, second=w2, addend=0, optional=False, flag=True, twolevel=True):
        consumer = lib(chained=True, weak_stream=b"" if flag else None, twolevel=twolevel,
                       deps=[(load, mid)], exports=first,
                       binds=[("got", 0, -3, "_candidate", optional, addend)])
        return {"/bin/tplan": exe(binds=[]), root: consumer, mid: lib(install=mid, exports=second)}

    for mode in (None, "--weak"):
        check(run(dylib_graph(), mode)[1].get("reason") == "weak_definition_coalescing",
              "chained dylib requires aliases")
    for other_def, source, value in [(w2, 1, 0x200001010), (strong, 2, 0x400001020)]:
        code, plan = run(dylib_graph(second=other_def), "--aliases")
        check(code == 0 and any(f.get("ordinal") == -3 and f["from"] == source
                                and int(f["value"], 16) == value for f in plan["fixups"]),
              "chained dylib weak provider " + str(plan.get("reason")))
    for bad in (dylib_graph(strong, strong), dylib_graph({}, {}), dylib_graph(addend=1),
                dylib_graph(flag=False), dylib_graph(twolevel=False)):
        check(run(bad, "--aliases")[0] != 0, "reject unsupported chained dylib lookup")
    code, plan = run(dylib_graph({}, {}, optional=True), "--aliases")
    check(code == 0 and any(f.get("ordinal") == -3 and not f["resolved"]
                            and int(f["value"], 16) == 0 for f in plan["fixups"]),
          "absent optional chained dylib lookup")

    def offsets(values=(0x1010, 0x1000), size=8, fileoff=0x1080, mixed=False):
        import struct
        data = bytearray(exe(chained=True, init_ptrs=int(mixed), rtti=struct.pack("<II", *values)))
        pos = data.index(b"__const\0")
        data[pos:pos+16] = b"__init_offsets".ljust(16, b"\0")
        struct.pack_into("<QII", data, pos+40, size, fileoff, 2)
        struct.pack_into("<I", data, pos+64, 0x16)
        return {"/bin/tplan": bytes(data), root: lib()}

    check(run(offsets(), "--weak")[1].get("reason") == "init_func_offsets",
          "initializer offsets require opt-in")
    code, plan = run(offsets(), "--aliases")
    check(code == 0 and [(i["image"], int(i["pc"], 16)) for i in plan["init_order"]][-2:]
          == [(0, 0x100001010), (0, 0x100001000)], "initializer offsets in table order")
    for malformed in [offsets(size=7), offsets(fileoff=0x1084), offsets(mixed=True),
                      offsets((0x1002, 0x1000)), offsets((0x4000, 0x1000)),
                      offsets((0xffffffff, 0x1000))]:
        check(run(malformed, "--aliases")[0] != 0, "reject invalid initializer offsets")

    framework = "Sample.framework/Versions/B/Sample"
    install = "@rpath/" + framework
    first_path = "/usr/lib/swift/" + framework
    bundle_path = "/Frameworks/" + framework

    def with_paths(name=install, relative="@executable_path/../Frameworks", off=12):
        paths = [g["cstr_cmd"](0x8000001c, [off], p) for p in ("/usr/lib/swift", relative)]
        return exe(deps=[(load, name)], extra_cmds=paths, chained=True)

    bundle = {"/bin/tplan": with_paths(), bundle_path: lib(install=install)}
    check(run(bundle, "--weak")[0] != 0, "run paths require opt-in")
    for key, store in [(bundle_path, bundle),
                       (first_path, {**bundle, first_path: lib(install=install)}),
                       (bundle_path, {**bundle, "/bin/tplan": with_paths(relative="@loader_path/../Frameworks")})]:
        code, plan = run(store, "--aliases")
        check(code == 0 and plan["images"][1]["path"] == key, "first declared run path in store")
    for bad in [{"/bin/tplan": with_paths(), install: lib(install=install)},
                {**bundle, first_path: lib()},
                {**bundle, "/bin/tplan": with_paths(off=8)},
                {**bundle, "/bin/tplan": with_paths(relative="@loader_path/../../Frameworks")},
                {**bundle, "/bin/tplan": with_paths(name="@rpath/../" + framework)}]:
        check(run(bad, "--aliases")[0] != 0, "reject invalid or absent run path")

    aliases = dict(g["LIB_EXPORTS"], _tp_add=(8, (1, "_forward")), _tp_value=(8, (1, "")))
    proxy = lib(deps=[(load, mid)], exports=aliases)
    end = lib(install=mid, exports={"_forward": (0, 0x1020), "_tp_value": (0, 0x4100)})
    for chained in (False, True):
        store = {"/bin/tplan": exe(chained=chained), root: proxy, mid: end}
        check(run(store, "--weak")[1].get("reason") == "export_reexport", "alias requires opt-in")
        code, p = run(store, "--aliases")
        check(code == 0, "direct alias plan")
        if not code:
            binds = {x["symbol"]: x for x in p["fixups"] if x["kind"] == "bind"}
            for sym, expected in [("_tp_add", 0x400001020), ("_tp_value", 0x400004108)]:
                b = binds[sym]
                check((b["ordinal"], b["from"], int(b["value"], 16)) == (1, 2, expected),
                      "alias provider and addend for " + sym)
    for ordinal, name, reason in [(0, "", "malformed"), (2, "", "bad_ordinal"),
                                  (1, "_absent", "unresolved_symbol")]:
        bad = lib(deps=[(load, mid)], exports=dict(aliases, _tp_add=(8, (ordinal, name))))
        check(run({**store, root: bad}, "--aliases")[1].get("reason") == reason, "alias control " + reason)


    lazy = ("la", 0, 1, "_tp_add", False, 0)
    for eager in (False, True):
        fixture = {"/bin/tplan": exe(helper=0x1080, eager=eager, binds=[lazy]), root: lib()}
        check(run(fixture, "--weak")[1].get("reason") == "duplicate_fixup", "pair requires opt-in")
        code, p = run(fixture, "--aliases")
        check(code == 0, "lazy pointer with ordinary or lazy bind")
        if not code:
            f, = [f for f in p["fixups"] if int(f["addr"], 16) == 0x100004040]
            check(f["kind"] == "bind" and f["lazy"] != eager and int(f["value"], 16) == 0x200001000,
                  "keep only the final bind")
    for eager in (False, True):
        optional = lazy[:-2] + (True, 0)
        fixture = {"/bin/tplan": exe(helper=0x1080, eager=eager, binds=[optional]), root: lib()}
        code, p = run(fixture, "--aliases")
        check(code == 0 and any(f.get("weak_import") and f["resolved"] and f["from"] == 1
              and int(f["value"], 16) == 0x200001000 for f in p["fixups"]), "present weak provider")
    for helper, binds in [(0x1000, [lazy]), (0x1082, [lazy]), (0x1090, [lazy]),
                          (0x1080, [lazy, lazy]), (0x1080, [lazy[:-1] + (8,)]),
                          (0x1080, [lazy[:3] + ("_not_here", True, 0)])]:
        bad = {"/bin/tplan": exe(helper=helper, binds=binds), root: lib()}
        check(run(bad, "--aliases")[1].get("reason") == "duplicate_fixup", "reject unchecked pair")

    def descriptor(offset=0x4200, flags=1):
        return {"/bin/tplan": exe(), root: lib(
            deps=[(load, leaf)], exports=dict(g["LIB_EXPORTS"], _thread=(flags, offset)),
            binds=[("tlv", 0, 1, "__tlv_bootstrap", False, 0)],
            tlv=dict(offsets=[0], data=bytes(4), bss=0)),
            leaf: lib(install=leaf, exports={"__tlv_bootstrap": (0, 0x1020)})}

    check(run(descriptor(), "--aliases")[0] == 0, "unused descriptor export")
    check(run(descriptor(), None)[1].get("reason") == "tlv_export", "strict descriptor refusal")
    for bad in [descriptor(0x4208), descriptor(0x4280), descriptor(0x1000), descriptor(flags=5),
                {**descriptor(), root: lib(exports=dict(g["LIB_EXPORTS"], _thread=(1, 0x4200)))},
                {**descriptor(), "/bin/tplan": exe(binds=[("got", 0, 1, "_thread", False, 0)])},
                {**descriptor(), "/bin/tplan": exe(binds=[("got", 0, 1, "_thread", True, 0)])},
                {**descriptor(), "/bin/tplan": exe(exports={"_alias": (8, (1, "_thread"))})}]:
        check(run(bad, "--aliases")[1].get("reason") == "tlv_export", "reject invalid or used TLV export")
    def imported(chained=False, size=8, addend=0, weak=False, symbol="_thread",
                 offset=0x4200, flags=1, align=3, fileoff=0x4000):
        binds = [] if symbol is None else [("got", 0, 1, symbol, weak, addend)]
        consumer = bytearray(lib(deps=[(load, mid)], binds=binds, chained=chained))
        pos = consumer.index(b"__got".ljust(16, b"\0"))
        consumer[pos:pos+16] = b"__thread_ptrs".ljust(16, b"\0")
        struct.pack_into("<QII", consumer, pos+40, size, fileoff, align)
        struct.pack_into("<I", consumer, pos+64, 0x14)
        return {**descriptor(), root: consumer, mid: lib(
            install=mid, deps=[(load, leaf)], exports={"_thread": (flags, offset)},
            binds=[("tlv", 0, 1, "__tlv_bootstrap", False, 0)],
            tlv=dict(offsets=[0], data=bytes(4), bss=0))}

    for chained in (False, True):
        sample = imported(chained)
        check(run(sample, "--weak")[1].get("reason") == "tlv_variable_pointers", "opt-in TLV pointers")
        for stride in (0x200000000, 0x300000000):
            code, p = run(sample, "--aliases", stride)
            check(code == 0 and any(f.get("symbol") == "_thread" and
                  int(f["addr"], 16) == stride + 0x4000 and int(f["value"], 16) == 3*stride + 0x4200
                  for f in p["fixups"]), "bind pointer to slid TLV descriptor " + str(p.get("reason")))
    for kw in (dict(size=16), dict(size=7), dict(addend=8), dict(weak=True), dict(flags=0),
               dict(symbol=None), dict(offset=0x4208), dict(align=2), dict(fileoff=0x4008)):
        check(run(imported(**kw), "--aliases")[0] != 0, "reject invalid TLV pointer " + str(kw))


    def local_thread(offset=0x4200, flags=5, ordinal=-3, weak=False, addend=0,
                     competing=None, pointer=True, marked=True, use=True):
        binds = [("tlv", 0, 1, "__tlv_bootstrap", False, 0)]
        if use:
            binds.append(("got", 0, ordinal, "_held", weak, addend))
        obj = bytearray(lib(chained=True, weak_stream=b"", deps=[(load, leaf)],
                            exports=dict(g["LIB_EXPORTS"], _held=(flags, offset)), binds=binds,
                            tlv=dict(offsets=[0], data=b"", bss=16)))
        if marked:
            struct.pack_into("<I", obj, 24, struct.unpack_from("<I", obj, 24)[0] | 0x8000)
        if pointer:
            pos = obj.index(b"__got".ljust(16, b"\0"))
            obj[pos:pos+16] = b"__thread_ptrs".ljust(16, b"\0")
            struct.pack_into("<Q", obj, pos+40, 8)
            struct.pack_into("<I", obj, pos+64, 0x14)
        exports = {"__tlv_bootstrap": (0, 0x1020)}
        if competing is not None:
            exports["_held"] = (competing, 0x1000)
        return {"/bin/tplan": exe(), root: obj, leaf: lib(install=leaf, exports=exports)}

    for stride in (0x200000000, 0x300000000):
        code, p = run(local_thread(), "--aliases", stride)
        check(code == 0 and any(f.get("symbol") == "_held" and f["from"] == 1 and
              f["ordinal"] == -3 and int(f["addr"], 16) == stride + 0x4000 and
              int(f["value"], 16) == stride + 0x4200 for f in p["fixups"]),
              "unique weak TLV descriptor " + str(p.get("reason")))
    for mode in (None, "--weak"):
        check(run(local_thread(), mode)[0] != 0, "weak TLV requires aliases")
    for kw in (dict(competing=0), dict(competing=4), dict(addend=8), dict(weak=True),
               dict(flags=1), dict(offset=0x4208), dict(ordinal=0), dict(pointer=False),
               dict(marked=False), dict(pointer=False, use=False)):
        check(run(local_thread(**kw), "--aliases")[0] != 0, "reject weak TLV " + str(kw))

    foreign = local_thread()
    foreign["/bin/tplan"] = exe(chained=True, weak_stream=b"",
                                binds=[("got", 0, -3, "_held", False, 0)])
    check(run(foreign, "--aliases")[0] != 0, "reject foreign weak TLV lookup")

    tag = 1 << 63
    table = "__ZTVN10__cxxabiv117__class_type_infoE"

    def record(symbol=table, provider="/usr/lib/libc++abi.dylib", name=b"3Foo",
               target=0x1080, slot=8, weak=False, addend=16, ordinal=1, bind=True,
               chain=None, high=0x80, twolevel=True):
        obj = lib(rtti=name, deps=[(load, provider)], chained=chain is not None, twolevel=twolevel,
                  rebases_data=[(slot, tag | target)],
                  binds=[("got", 32, ordinal, symbol, weak, addend)] if bind else [])
        if chain is not None:
            obj = g["chained_type_name"](obj, slot, target, high, chain)
        return {"/bin/tplan": exe(), root: obj,
                provider: lib(install=provider, exports={symbol: (0, 0x1000)})}

    for symbol in [table, "__ZTVN10__cxxabiv120__si_class_type_infoE",
                   "__ZTVN10__cxxabiv121__vmi_class_type_infoE"]:
        for stride in (0x200000000, 0x300000000):
            code, p = run(record(symbol), "--aliases", stride)
            check(code == 0 and any(f["kind"] == "rebase" and int(f["addr"], 16) == stride + 0x4108
                  and int(f["value"], 16) == tag | (stride + 0x1080) for f in p["fixups"]),
                  "tagged RTTI slide " + symbol + str(p.get("reason", "")))
    for mode in (None, "--weak"):
        check(run(record(), mode)[1].get("reason") == "rebase_target_outside_image", "RTTI opt-in")
    for change in [dict(symbol="_other"), dict(provider=other), dict(name=None), dict(name=b""),
                   dict(name=b"x"*32), dict(name=b"bad!"), dict(slot=16), dict(target=0x1000),
                   dict(target=(1 << 62) | 0x1080), dict(weak=True), dict(addend=8), dict(bind=False)]:
        check(run(record(**change), "--aliases")[1].get("reason") == "rebase_target_outside_image",
              "invalid marked record " + str(change))
    check(run(record(ordinal=2), "--aliases")[0] != 0, "invalid typeinfo ordinal")

    for stride in (0x200000000, 0x300000000):
        code, p = run(record(chain=2), "--aliases", stride)
        check(code == 0 and any(f["kind"] == "rebase" and int(f["addr"], 16) == stride + 0x4108
              and int(f["value"], 16) == tag | (stride + 0x1080) for f in p["fixups"]),
              "chained dylib RTTI slide " + str(p.get("reason", "")))
    for mode in (None, "--weak"):
        check(run(record(chain=2), mode)[1].get("reason") == "chained_high8", "chained RTTI opt-in")
    check(run(record(chain=6), "--aliases")[1].get("reason") == "chained_high8",
          "dylib does not inherit executable offset tags")
    for change in [dict(provider=other), dict(symbol="_other"), dict(name=b"bad!"),
                   dict(slot=16), dict(target=0x1000), dict(weak=True), dict(addend=8),
                   dict(bind=False), dict(high=0x81), dict(twolevel=False)]:
        check(run(record(chain=2, **change), "--aliases")[0] != 0,
              "invalid chained RTTI " + str(change))


def jq_case():
    """A12-1 positive: the untouched jq 1.8.2 (MH_HAS_TLV_DESCRIPTORS, one __thread_vars
    descriptor) plans ok. Its one dependency, libSystem, is not in Tirol's store, so a test-only
    stand-in generated from the imports llvm-objdump lists exports exactly those names."""
    jq = os.environ.get("JQ")
    if not jq:
        if os.environ.get("TIROL_PLAN_NO_JQ") == "1":
            print("SKIPPED jq TLV case (TIROL_PLAN_NO_JQ=1)")
            return
        check(False, "jq binary available (set JQ=path or run check.sh)")
        return
    sha = hashlib.sha256(open(jq, "rb").read()).hexdigest()
    check(sha == JQ_SHA256, "jq is the untouched vendor binary (%s)" % sha[:16])
    ll, err = llvm_chained(jq)
    check(ll is not None, "llvm reads jq %s" % (err or ""))
    if ll is None:
        return
    d = os.path.join(OUT, "jq")
    os.makedirs(d, exist_ok=True)
    names = sorted({s for (a, k, s, _) in ll if k == "bind"})
    with open(os.path.join(d, "names"), "w") as fh:
        fh.write("\n".join(names) + "\n")
    lib = os.path.join(d, "libSystem.B.dylib")
    subprocess.run([sys.executable, "-I", os.path.join(HERE, "fixtures", "gen.py"), "--stub", lib, JQ_LIB,
                    os.path.join(d, "names")], check=True)
    # alone, jq is no longer refused for TLV: it stops at its absent dependency
    code, p = tplan(["--main", "/usr/bin/jq", "--image", "/usr/bin/jq=" + jq])
    check((code, p.get("status"), p.get("reason"), p.get("detail")) == (1, "fail", "missing_dylib", JQ_LIB),
          "jq alone: %s %s %s" % (p.get("status"), p.get("reason"), p.get("detail")))
    code, p = tplan(["--main", "/usr/bin/jq", "--image", "/usr/bin/jq=" + jq, "--image", "%s=%s" % (JQ_LIB, lib),
                     "--slide", JQ_LIB + "=0x200000000"])
    check(code == 0 and p.get("status") == "ok", "jq + stand-in libSystem plans ok: %s %s %s"
          % (p.get("status"), p.get("reason", ""), p.get("detail", "")))
    if code != 0:
        return
    mine = {(a, k, s) for (a, k, s, _) in plan_fixups(p, 0)}
    check(mine == {(a, k, s) for (a, k, s, _) in ll}, "llvm fixups == plan fixups: jq (%d)" % len(mine))
    binds = {a: s for (a, k, s, _) in ll if k == "bind"}
    lt, pt = llvm_tlv(jq, 0, binds), plan_tlv(p["images"][0])
    check(lt == pt and lt["count"] == 1, "llvm TLV == plan TLV: jq (%s descriptors)" % (lt or {}).get("count"))
    if lt != pt:
        print("     llvm %s\n     plan %s" % (json.dumps(lt), json.dumps(pt)))
    with open(os.path.join(d, "plan.json"), "w") as fh:
        json.dump(p["images"][0]["tlv"], fh, indent=1)
    print("INFO jq TLV record: %s" % json.dumps(p["images"][0]["tlv"]))


JQ_SHA256 = "2d75340ba57a4b4b4c8708a21c2dc8e958a48aaa8bba13b27f77f6e4c0eca07e"
JQ_LIB = "/usr/lib/libSystem.B.dylib"


def main():
    vec = json.load(open(os.path.join(HERE, "vectors", "v0.json")))
    shutil.rmtree(OUT, ignore_errors=True)
    subprocess.run([sys.executable, "-I", os.path.join(HERE, "fixtures", "gen.py"), OUT], check=True)
    manifest = json.load(open(os.path.join(OUT, "manifest.json")))

    # 1. fixture bytes are exactly the pinned ones
    for case, entries in sorted(manifest["cases"].items()):
        got = {e["install"]: e["sha256"] for e in entries}
        check(got == vec["fixtures"].get(case), "sha256 %s" % case)
    check(sorted(manifest["cases"]) == sorted(vec["fixtures"]), "fixture case set")

    # 2. independent reader: llvm-objdump sees the same fixups the planner plans (slide 0 = unslid)
    have_llvm = shutil.which(OBJDUMP) is not None
    if not have_llvm and os.environ.get("TIROL_PLAN_NO_LLVM") == "1":
        print("SKIPPED llvm-objdump cross-check (TIROL_PLAN_NO_LLVM=1)")
    else:
        check(have_llvm, "llvm-objdump available (%s)" % OBJDUMP)
        if have_llvm:
            ver = subprocess.run([OBJDUMP, "--version"], capture_output=True, text=True).stdout
            m = re.search(r"LLVM version (\S+)", ver)
            print("INFO llvm-objdump %s" % (m.group(1) if m else "?"))
            for case in ("base", "chained", "weak_dylib_absent", "file_only_segment", "flat_namespace", "tlv",
                         "tlv_chained"):
                code, p = tplan(store_args(case, manifest) + ["--slide", "/usr/lib/libtplan.dylib=0x200000000"])
                check(code == 0, "%s plans at main slide 0" % case)
                for i, im in enumerate(p.get("images", [])):
                    path = os.path.join(OUT, case, os.path.basename(im["path"]))
                    if case.endswith("chained"):
                        ll, err = llvm_chained(path)
                    else:
                        ll, err = llvm_fixups(path, 0)
                    check(ll is not None, "llvm reads %s %s %s" % (case, im["path"], err or ""))
                    if ll is None:
                        continue
                    # compare locations and symbols; lib addresses are printed unslid by llvm
                    slide = int(im["slide"], 16)
                    mine = {(a - slide, k, s) for (a, k, s, _) in plan_fixups(p, i)}
                    theirs = {(a, k, s) for (a, k, s, _) in ll}
                    check(mine == theirs, "llvm fixups == plan fixups: %s %s (%d)" % (case, im["path"], len(mine)))
                    binds = {a: s for (a, k, s, _) in ll if k == "bind"}
                    lt, pt = llvm_tlv(path, slide, binds), plan_tlv(im)
                    check(lt == pt, "llvm TLV == plan TLV: %s %s (%s descriptors)"
                          % (case, im["path"], (lt or {}).get("count", "no") if isinstance(lt, dict) else lt))
                    if lt != pt:
                        print("     llvm %s\n     plan %s" % (json.dumps(lt), json.dumps(pt)))
            # the deliberately bad fixup and file-range cases are rejected by llvm too
            for case in ("bind_out_of_bounds", "rebase_into_text", "file_only_past_eof"):
                ll, err = llvm_fixups(os.path.join(OUT, case, "tplan"), 0)
                check(ll is None, "llvm also rejects %s: %s" % (case, err))

            jq_case()

    reexport_cases()

    # 3. planner output against the vector
    for name, c in sorted(vec["cases"].items()):
        args = store_args(c["fixture"], manifest)
        for path, s in sorted(c.get("slides", {}).items()):
            args += ["--slide", "%s=%s" % (path, s)]
        code, p = tplan(args)
        exp = c["expect"]
        ok = code == exp["exit"] and all(p.get(k) == v for k, v in exp.items() if k != "exit")
        check(ok, "vector %s: %s %s" % (name, p.get("status"), p.get("reason", "")))
        if not ok:
            print("     expected %s\n     observed exit=%d %s" % (json.dumps(exp), code, json.dumps(p)[:600]))

    print("A12 check: %s (%d failures)" % ("PASS" if not failures else "FAIL", len(failures)))
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
