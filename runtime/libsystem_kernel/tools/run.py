#!/usr/bin/env python3
"""L04 build, inspection, round-trip and guest-run check. Original, Apache-2.0. Stdlib only.

  python3 -I tools/run.py [--out DIR] [--mutant NAME] [--write-vectors] [--no-pin]

Steps (each prints PASS/FAIL; exit 0 only if all pass):
  gen        tools/gen.py writes the stubs from facts/xnu-l04.json (checks A02 on the way)
  build      assemble, compile and link libsystem_kernel.dylib twice; bytes identical
  inspect    arm64 dylib, install name, no dependencies, no undefined symbols, no
             rebases or binds, export set equal to table.json
  roundtrip  decode every BSD and Mach stub's words with A02's decoder (spec/arm64/
             decode.py); the decoded {symbol: number} table must equal the generated table,
             cover every real row of the recorded facts, and agree with A02's facts
  e04        every symbol of the E04 stand-in list is exported
  consts     constants hard-coded in src/mach_msg.c equal the recorded facts
  guest      QEMU virt TCG runs the library bytes at EL0 against a fake kernel at two
             slides; the serial transcript must equal vectors/v0.txt
"""
import argparse
import hashlib
import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = os.path.dirname(os.path.dirname(HERE))
C04 = os.path.join(ROOT, "runtime/libsystem/harness")  # boot.S, reused by path
INSTALL_NAME = "/usr/lib/system/libsystem_kernel.dylib"
TARGET = "arm64-apple-macos14"
SLIDES = [0x48000000, 0x4C000000]
CFLAGS = ["-O2", "-ffreestanding", "-fno-builtin", "-nostdlib", "-fno-stack-protector",
          "-ffixed-x18", "-fno-exceptions", "-fno-unwind-tables", "-fno-asynchronous-unwind-tables"]
results = []


def step(name, ok, detail=""):
    results.append((name, ok))
    print(("PASS " if ok else "FAIL ") + name + (": " + detail if detail else ""), flush=True)
    return ok


def run(cmd, **kw):
    return subprocess.run(cmd, check=True, capture_output=True, text=True, **kw).stdout


def sha(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def build(out, mutant, legacy=False):
    """gen + compile + link into OUT; returns the dylib path."""
    os.makedirs(out, exist_ok=True)
    gen = os.path.join(out, "gen")
    cmd = [sys.executable, "-I", os.path.join(HERE, "tools/gen.py"), gen]
    if legacy:
        cmd.append("--legacy")
    if mutant:
        cmd += ["--mutant", mutant]
    run(cmd)
    objs = []
    for s in [os.path.join(gen, "bsd.S"), os.path.join(gen, "mach.S"),
              os.path.join(gen, "mig_unsupported.S"), os.path.join(HERE, "src/errno.S")]:
        o = os.path.join(out, os.path.basename(s) + ".o")
        defs = ["-DL04_MUTANT_ERRNO_IN_SLOT"] if (mutant == "errno_in_slot" and s.endswith("errno.S")) else []
        run(["clang", "--target=" + TARGET] + defs + ["-c", s, "-o", o])
        objs.append(o)
    for c in [os.path.join(gen, "mig.c"), os.path.join(HERE, "src/mach_msg.c")]:
        o = os.path.join(out, os.path.basename(c) + ".o")
        run(["clang", "--target=" + TARGET] + CFLAGS + ["-I", os.path.join(HERE, "src"), "-c", c, "-o", o])
        objs.append(o)
    lib = os.path.join(out, "libsystem_kernel.dylib")
    run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0", "-dylib",
         "-install_name", INSTALL_NAME, "-compatibility_version", "1.0.0",
         "-current_version", "1.0.0", "-o", lib] + objs)
    return lib


def objdump(*args):
    return run(["llvm-objdump", "--macho"] + list(args))


def exports_trie(lib):
    out = objdump("--exports-trie", lib)
    return {m.group(2): int(m.group(1), 16) for m in re.finditer(r"^0x([0-9A-Fa-f]+)\s+(\S+)$", out, re.M)}


def segments(hdr):
    segs = []
    for m in re.finditer(r"cmd LC_SEGMENT_64\n.*?segname (\S+)\n\s+vmaddr 0x([0-9a-f]+)\n\s+vmsize 0x([0-9a-f]+)\n"
                         r"\s+fileoff (\d+)\n\s+filesize (\d+)", hdr, re.S):
        segs.append((m.group(1), int(m.group(2), 16), int(m.group(3), 16), int(m.group(4)), int(m.group(5))))
    return segs


def cname(sym):
    """Mach-O symbol -> the ELF/C name the harness uses (one leading underscore less)."""
    return sym[1:]


def ident(sym):
    return cname(sym).replace("$", "_")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(HERE, "build"))
    ap.add_argument("--legacy", action="store_true")
    ap.add_argument("--mutant", default=None)
    ap.add_argument("--write-vectors", action="store_true")
    ap.add_argument("--no-pin", action="store_true", help="skip the pinned steps (mutants.py)")
    ap.add_argument("--timeout", type=float, default=60.0)
    a = ap.parse_args()
    out = a.out
    P = lambda *p: os.path.join(out, *p)
    tools = {t: (run([t, "--version"]).splitlines() or ["?"])[0] for t in ["clang", "ld64.lld", "llvm-objdump"]}
    tools["qemu-system-aarch64"] = run(["qemu-system-aarch64", "--version"]).splitlines()[0]

    # gen + build -------------------------------------------------------------------------
    try:
        lib = build(out, a.mutant, a.legacy)
        again = build(P("again"), a.mutant, a.legacy)
    except subprocess.CalledProcessError as e:
        step("build", False, ((e.stderr or "") + (e.stdout or "")).strip()[-300:])
        print("RESULT FAIL")
        return 1
    step("gen_and_build", True)
    step("build_reproducible", sha(lib) == sha(again), sha(lib))
    table = json.load(open(P("gen", "table.json")))
    facts = json.load(open(os.path.join(HERE, "facts/xnu-l04.json")))
    a02 = {f["id"]: f for f in json.load(open(os.path.join(ROOT, "spec/arm64/facts.json")))["facts"]}

    # inspect -----------------------------------------------------------------------------
    hdr = objdump("--private-headers", lib)
    step("inspect_dylib_arm64_all", re.search(r"MH_MAGIC_64\s+ARM64\s+ALL\s+0x00\s+DYLIB", hdr) is not None)
    step("inspect_install_name", re.search(r"cmd LC_ID_DYLIB\n.*\n\s+name " + re.escape(INSTALL_NAME) + r" ", hdr) is not None)
    deps = [l for l in re.findall(r"cmd (LC_\w+)", hdr) if l in
            ("LC_LOAD_DYLIB", "LC_LOAD_WEAK_DYLIB", "LC_REEXPORT_DYLIB", "LC_LAZY_LOAD_DYLIB",
             "LC_LOAD_UPWARD_DYLIB", "LC_LOAD_DYLINKER", "LC_RPATH")]
    step("inspect_no_dependencies", not deps, ",".join(deps))
    undef = run(["llvm-nm", "-u", lib]).split()
    step("inspect_no_undefined", not undef and "NOUNDEFS" in hdr, " ".join(undef[:10]))
    rb = objdump("--rebase", "--bind", "--lazy-bind", "--weak-bind", lib)
    fix = [l for l in rb.splitlines() if re.match(r"^__\w+\s+__\w+\s+0x", l)]
    step("inspect_no_rebase_or_bind", not fix, "; ".join(fix[:3]))
    trie = exports_trie(lib)
    want = sorted(table["exports"])
    extra, missing = sorted(set(trie) - set(want)), sorted(set(want) - set(trie))
    step("inspect_exact_exports", not extra and not missing,
         "%d exports; extra %s missing %s" % (len(trie), extra[:5], missing[:5]))
    nm = run(["llvm-nm", "-m", "--defined-only", lib])
    text = re.search(r"sectname __text\n\s+segname __TEXT\n\s+addr 0x([0-9a-f]+)\n\s+size 0x([0-9a-f]+)", hdr)
    text_start, text_size = int(text.group(1), 16), int(text.group(2), 16)
    priv = {m.group(2): int(m.group(1), 16) for m in re.finditer(
        r"^([0-9a-f]+) \(__DATA,__data\) non-external \(was a private external\) (\S+)$", nm, re.M)}
    segs = segments(hdr)
    with open(lib, "rb") as f:
        image = f.read()

    # roundtrip ---------------------------------------------------------------------------
    sys.path.insert(0, os.path.join(ROOT, "spec/arm64"))
    import decode  # noqa: E402  (A02's independent decoder)

    def word(addr):  # __TEXT fileoff 0 == vmaddr 0 (checked here)
        return int.from_bytes(image[addr:addr + 4], "little")

    text_seg = [s for s in segs if s[0] == "__TEXT"]
    step("roundtrip_text_identity_mapped", len(text_seg) == 1 and text_seg[0][1] == 0 and text_seg[0][3] == 0)

    def dec(addr):
        try:
            return decode.decode(word(addr))
        except decode.DecodeError:
            return None

    def brk(addr):
        w = word(addr)
        return (w >> 5) & 0xffff if (w & 0xFFE0001F) == 0xD4200000 else None

    def b_target(addr):  # unconditional B (not in A02's decoder, checked by hand)
        w = word(addr)
        if (w & 0xFC000000) != 0x14000000:
            return None
        off = w & 0x3FFFFFF
        return addr + ((off - (1 << 26)) if off & (1 << 25) else off) * 4

    if not a.legacy:
        # Decode the linked instructions against the independently recorded XNU
        # rows, not just the selectors used to generate them.
        import csv
        with open(os.path.join(HERE, "owners.tsv")) as src:
            owners = list(csv.DictReader(src, delimiter="\t"))
        # Sorted distinct names from f68c3c84:research/darling-l04/gaps.json.
        inventory = "\n".join(sorted(r["symbol"] for r in owners)).encode()
        step("pinned_gap_inventory", len(owners) == 123 and hashlib.sha256(inventory).hexdigest()
             == "5c094ea5d97f7ee764ec20339ad55f5a48f5a5991700973b3e1490b98200b5ec")
        required = {r["symbol"] for r in owners if r["owner"] == "libsystem_kernel"}
        absent = sorted(required - trie.keys())
        extra = sorted((trie.keys() - required) & {r["symbol"] for r in owners})
        step("public_exports", not absent and not extra,
             f"{len(required)} required, missing {absent}, unexpected {extra}")
        numbers = {r["name"]: r["nr"] for t in ("bsd", "mach") for r in facts[t]
                   if r["impl"] in ("real", "machdep")}
        numbers["machdep.set_tsd"] = int(a02["machdep.nr"]["value"].split(",")[0].split("=")[1], 0)
        bad = []
        with open(os.path.join(HERE, "facts/wrappers.tsv")) as src:
            wrappers = list(csv.DictReader(src, delimiter="\t"))
        for row in wrappers:
            sym = row["symbol"]
            expected_nr = numbers[row["entry"]]
            # posix_spawn constructs a descriptor before calling its raw stub.
            addr = trie.get("___posix_spawn" if sym == "_posix_spawn" else sym)
            if sym == "__thread_set_tsd_base" and addr and dec(addr) != {"op": "movz", "rd": 3, "imm": 2}:
                bad.append(sym + " wrong machdep operation")
            actual = None
            if addr is not None:
                for pc in range(addr, addr + 32, 4):
                    op = dec(pc)
                    if op and op["op"] == "ret":
                        break
                    if op and op["op"] in ("movz", "movn") and op["rd"] == 16:
                        if dec(pc + 4) == {"op": "svc", "imm": 0x80}:
                            actual = op["imm"] if op["op"] == "movz" else op["value"]
                        break
            if actual != expected_nr or int(row["selector"]) != expected_nr:
                bad.append(f"{sym} got {actual} want {expected_nr}")
        step("public_selectors", not bad, ", ".join(bad) or f"{len(wrappers)} XNU entries")

    decoded_bsd, bad = {}, []
    for sym, row in sorted(table["bsd"].items()):
        ad = trie.get(sym)
        if ad is None:
            bad.append(sym + ":unexported")
            continue
        d0, d1 = dec(ad), dec(ad + 4)
        if not d0 or d0.get("op") != "movz" or d0.get("rd") != 16:
            bad.append(sym + ":movz")
            continue
        nr = d0["imm"]
        if row["kind"] == "unsupported":
            ok = brk(ad + 4) == 0x4c04 and dec(ad + 8) == {"op": "ret", "rn": 30}
        elif d1 != {"op": "svc", "imm": 0x80}:
            ok = False
        elif nr == a02["bsd.nr.exit"]["value"]:
            ok = brk(ad + 8) == 0xc04
        else:
            d2 = dec(ad + 8)
            ok = d2 is not None and d2["op"] == "b.cond" and d2["cond"] == "hs"
            if ok:
                tramp = ad + 8 + d2["offset"] if "offset" in d2 else None
                ok = tramp is not None and b_target(tramp) == trie.get(row["cerror"])
            ok = ok and dec(ad + 12) == {"op": "ret", "rn": 30}
        if not ok:
            bad.append(sym + ":shape")
        decoded_bsd[sym] = nr
        for al in row["aliases"]:
            if trie.get(al) != ad:
                bad.append(al + ":alias")
    step("roundtrip_bsd_stub_shapes", not bad, " ".join(bad[:8]))
    gen_bsd = {s: r["nr"] for s, r in table["bsd"].items()}
    step("roundtrip_bsd_decoded_equals_table", decoded_bsd == gen_bsd, "%d stubs" % len(decoded_bsd))
    real = [r for r in facts["bsd"] if r["impl"] not in ("nosys", "enosys") and r["name"] not in ("nosys", "enosys")]
    by_nr = {r["nr"]: r for r in real}
    alias_names = {x["alias"] for x in facts["libsyscall"]["aliases"]}
    unmatched = []
    for r in real:
        base = r["name"][4:] if r["name"].startswith("sys_") else r["name"]
        if r["nr"] in decoded_bsd.values():
            continue
        if "_" + base in alias_names:  # taken over by an alias (e.g. _fstat -> fstat64)
            continue
        unmatched.append("%d:%s" % (r["nr"], r["name"]))
    stray = sorted(s for s, n in decoded_bsd.items() if n not in by_nr)
    names = [s for s, n in decoded_bsd.items() if n in by_nr and table["bsd"][s]["name"] !=
             (by_nr[n]["name"][4:] if by_nr[n]["name"].startswith("sys_") else by_nr[n]["name"])]
    step("roundtrip_bsd_covers_facts", not unmatched and not stray and not names,
         "%d real rows; unmatched %s stray %s names %s" % (len(real), unmatched[:5], stray[:5], names[:5]))

    decoded_mach, bad = {}, []
    for sym in sorted(table["mach"]):
        ad = trie.get(sym)
        d0 = dec(ad) if ad is not None else None
        if not d0 or d0.get("op") != "movn" or d0.get("rd") != 16 or dec(ad + 4) != {"op": "svc", "imm": 0x80} \
                or dec(ad + 8) != {"op": "ret", "rn": 30}:
            bad.append(sym)
            continue
        decoded_mach[sym] = d0["value"]
    step("roundtrip_mach_stub_shapes", not bad, " ".join(bad[:8]))
    gen_mach = {s: r["nr"] for s, r in table["mach"].items()}
    step("roundtrip_mach_decoded_equals_table", decoded_mach == gen_mach, "%d traps" % len(decoded_mach))
    want_mach = {"_" + r["name"]: r["nr"] for r in facts["user_traps"]}
    want_mach["_mach_absolute_time"] = a02["mach.nr.abstime"]["value"]
    want_mach["_mach_continuous_time"] = -4
    kern = {r["nr"]: r for r in facts["mach"]}
    invalid = sorted(s for s, n in decoded_mach.items() if kern.get(n, {}).get("impl") == "invalid")
    step("roundtrip_mach_equals_user_traps", decoded_mach == want_mach,
         "%d user traps + 2 machdep; kernel-invalid on arm64: %s" % (len(facts["user_traps"]), invalid))

    a02_map = {"bsd.nr.exit": "___exit", "bsd.nr.write": "_write", "bsd.nr.getpid": "_getpid",
               "mach.nr.reply_port": "_mach_reply_port", "mach.nr.thread_self": "_thread_self_trap",
               "mach.nr.task_self": "_task_self_trap", "mach.nr.host_self": "_host_self_trap",
               "mach.nr.abstime": "_mach_absolute_time", "msg.nr.mach_msg": "_mach_msg_trap",
               "msg.nr.mach_msg2": "_mach_msg2_trap"}
    byaddr = {}
    for s, n in list(decoded_bsd.items()) + list(decoded_mach.items()):
        byaddr[trie[s]] = n
    diffs = ["%s=%s want %s" % (s, byaddr.get(trie.get(s)), a02[f]["value"]) for f, s in a02_map.items()
             if byaddr.get(trie.get(s)) != a02[f]["value"]]
    if -30 in decoded_mach.values():
        diffs.append("slot -30 exported")
    step("roundtrip_agrees_with_a02", not diffs, "; ".join(diffs) or "%d facts" % len(a02_map))

    mig_ids = {}
    for sub in facts["mig"].values():
        for r in sub["routines"]:
            mig_ids["_" + r["name"]] = sub["base"] + r["index"]
    tmig = {s: r["id"] for s, r in table["mig"].items()}
    step("roundtrip_mig_ids_equal_facts", tmig == mig_ids and all(s in trie for s in tmig),
         "%d routines, %d generated" % (len(tmig), sum(1 for r in table["mig"].values() if "why" not in r)))

    # e04 stand-in ------------------------------------------------------------------------
    e04 = json.load(open(os.path.join(HERE, "facts/e04-standin.json")))
    need = sorted({s for group in e04["services"].values() for s in group})
    miss = [s for s in need if s not in trie]
    step("e04_standin_exported", not miss, "%d symbols; missing %s" % (len(need), miss))

    # consts ------------------------------------------------------------------------------
    src = open(os.path.join(HERE, "src/mach_msg.c")).read()
    defs = {m.group(1): int(m.group(2), 0) for m in re.finditer(r"^#define (\w+) (0x[0-9a-fA-F]+|\d+)$", src, re.M)}
    cd = ["%s=%d facts %s" % (k, v, facts["consts"].get(k, {}).get("value")) for k, v in defs.items()
          if facts["consts"].get(k, {}).get("value") != v]
    step("consts_mach_msg_match_facts", defs and not cd, "; ".join(cd) or "%d constants" % len(defs))

    # guest -------------------------------------------------------------------------------
    transcript = os.path.join(HERE, "vectors/v0.txt" if a.legacy else "vectors/l04-2.txt")
    with open(transcript) if os.path.exists(transcript) else open(os.devnull) as f:
        expected = f.read()
    transcripts = []
    migmax = {s: r for s, r in table["mig"].items() if "why" not in r}
    nrs = {r["name"]: r["nr"] for r in table["bsd"].values()}
    for slide in SLIDES:
        g = P("guest-%x" % slide)
        os.makedirs(g, exist_ok=True)
        h = ["/* generated by tools/run.py */",
             "#define LIB_BASE 0x%xul" % slide,
             "#define LIB_TEXT_START 0x%xul" % (slide + text_start),
             "#define LIB_TEXT_END 0x%xul" % (slide + text_start + text_size),
             "#define ERRNO_STATIC 0x%xul" % (slide + priv["_l04_errno_main"]),
             "#define REPLY_STATIC 0x%xul" % (slide + priv["_l04_reply_port_main"])]
        for k, s in [("MACH_MSG", "_mach_msg_trap"), ("REPLY_PORT", "_mach_reply_port"),
                     ("TASK_SELF", "_task_self_trap"), ("MOD_REFS", "__kernelrpc_mach_port_mod_refs_trap")]:
            h.append("#define NR_%s (%d)" % (k, table["mach"][s]["nr"]))
        for n in ["write", "write_nocancel", "read", "close", "close_nocancel", "open", "getpid", "mmap"]:
            h.append("#define NR_%s %d" % (n, nrs[n]))
        for s in sorted(trie):
            h.append("#define ADDR_%s 0x%xul" % (ident(s), slide + trie[s]))
        h.append("struct bsdrow { u64 addr; i64 nr; u32 kind; const char *name; };")
        h.append("static const struct bsdrow bsd[] = {")
        for s, r in sorted(table["bsd"].items()):
            kind = 1 if r["kind"] == "unsupported" else 2 if r["nr"] == 1 else 0
            h.append('  {0x%xul, %d, %d, "%s"},' % (slide + trie[s], r["nr"], kind, s))
        h.append("};\n#define BSD_ROWS %d" % len(table["bsd"]))
        h.append("struct machrow { u64 addr; i64 nr; const char *name; };")
        h.append("static const struct machrow mach[] = {")
        h += ['  {0x%xul, %d, "%s"},' % (slide + trie[s], r["nr"], s) for s, r in sorted(table["mach"].items())]
        h.append("};\n#define MACH_ROWS %d" % len(table["mach"]))
        uns = sorted((s, r) for s, r in table["mig"].items() if "why" in r)
        h.append("struct migurow { u64 addr; u32 id; const char *name; };")
        h.append("static const struct migurow migu[] = {")
        h += ['  {0x%xul, %d, "%s"},' % (slide + trie[s], r["id"], s) for s, r in uns]
        h.append("};\n#define MIGU_ROWS %d" % len(uns))
        h.append("struct migmaxrow { const char *name; u32 req_max, rep_max; };")
        h.append("static const struct migmaxrow migmax[] = {")
        h += ['  {"%s", %d, %d},' % (cname(s), r["req_max"], r["rep_max"]) for s, r in sorted(migmax.items())]
        h.append("};\n#define MIGMAX_ROWS %d" % len(migmax))
        with open(os.path.join(g, "gen.h"), "w") as f:
            f.write("\n".join(h) + "\n")
        with open(os.path.join(g, "syms.ld"), "w") as f:
            f.write("".join('"%s" = 0x%x;\n' % (cname(s), slide + trie[s]) for s in sorted(trie)))
        cflags = ["clang", "--target=aarch64-none-elf", "-ffreestanding", "-fno-builtin", "-nostdlib",
                  "-mgeneral-regs-only", "-mstrict-align", "-ffixed-x18", "-fno-pic", "-O1",
                  "-fno-stack-protector", "-I", os.path.join(HERE, "harness"), "-I", os.path.join(HERE, "tests"), "-I", g,
                  "-I", P("gen"), "-c"]
        objs = []
        for s in [os.path.join(C04, "boot.S"), os.path.join(HERE, "harness/kernel.c"),
                  os.path.join(HERE, "harness/driver.c")]:
            o = os.path.join(g, os.path.basename(s) + ".o")
            run(cflags + [s, "-o", o])
            objs.append(o)
        elf = os.path.join(g, "harness.elf")
        run(["ld.lld", "-T", os.path.join(HERE, "harness/link.ld"), "-o", elf] + objs + [os.path.join(g, "syms.ld")])
        loaders = []
        for name, va, vs, fo, fs in segs:
            if fs == 0 or name == "__LINKEDIT":
                continue
            blob = os.path.join(g, "seg" + name + ".bin")
            with open(blob, "wb") as f:
                f.write(image[fo:fo + fs])
            loaders += ["-device", "loader,file=%s,addr=0x%x,force-raw=on" % (blob, slide + va)]
        cmd = ["qemu-system-aarch64", "-M", "virt", "-cpu", "cortex-a57", "-m", "512", "-nographic",
               "-monitor", "none", "-serial", "stdio", "-nic", "none", "-no-reboot", "-kernel", elf] + loaders
        try:
            p = subprocess.run(cmd, capture_output=True, timeout=a.timeout)
            serial = p.stdout.decode("ascii", "replace").replace("\r\n", "\n")
            qerr = p.stderr.decode("ascii", "replace").strip()
        except subprocess.TimeoutExpired as e:
            serial = (e.stdout or b"").decode("ascii", "replace") + "L04 HOST TIMEOUT\n"
            qerr = (e.stderr or b"").decode("ascii", "replace").strip()
        start = serial.find("L04 K BOOT")
        serial = serial[start:] if start >= 0 else serial
        with open(os.path.join(g, "serial.txt"), "w") as f:
            f.write(serial)
        transcripts.append(serial)
        if a.write_vectors:
            with open(transcript, "w") as f:
                f.write(serial)
            expected = serial
        ok = serial == expected and "L04 K END" in serial and "FAIL" not in serial
        detail = "" if serial == expected else first_diff(expected, serial)
        if not ok and qerr:
            detail += "; qemu stderr: " + " | ".join(qerr.splitlines()[-3:])[:300]
        fails = [l for l in serial.splitlines() if " FAIL " in l or "L04 K " in l and any(
            w in l for w in ("MISMATCH", "BAD", "FAULT", "PANIC", "MIG_", "TOO", "CTL_FROM_LIB"))]
        if fails:
            detail += "; " + " | ".join(fails[:6])
        step("guest_slide_0x%x" % slide, ok, detail)
    step("guest_slides_identical", len(transcripts) == 2 and transcripts[0] == transcripts[1])

    # pinned ------------------------------------------------------------------------------
    pin_path = os.path.join(HERE, "vectors/v0.json" if a.legacy else "vectors/l04-2.json")
    pin = {"v": 0, "note": "Pinned outputs of tools/run.py. Library bytes are compared only when "
           "clang reports the same version; everything else on every run.",
           "install_name": INSTALL_NAME, "clang": tools["clang"], "lib_sha256": sha(lib),
           "table_sha256": sha(P("gen", "table.json")),
           "exports": len(trie), "transcript_sha256": hashlib.sha256(expected.encode()).hexdigest()}
    if a.write_vectors:
        with open(pin_path, "w") as f:
            f.write(json.dumps(pin, indent=1) + "\n")
    if a.no_pin:
        print("SKIPPED pinned steps (--no-pin)")
    else:
        old = json.load(open(pin_path))
        step("pinned_table_and_transcript", all(old.get(k) == pin[k] for k in
             ("install_name", "table_sha256", "exports", "transcript_sha256")))
        if old.get("clang") == pin["clang"]:
            step("pinned_library_bytes", old.get("lib_sha256") == pin["lib_sha256"], pin["lib_sha256"])
        else:
            print("SKIPPED pinned_library_bytes: pinned with %r, running %r" % (old.get("clang"), pin["clang"]))

    with open(P("result.json"), "w") as f:
        json.dump({"v": 0, "lib_sha256": sha(lib), "tools": tools, "mutant": a.mutant,
                   "steps": [{"name": n, "ok": ok} for n, ok in results]}, f, indent=1)
    bad = [n for n, ok in results if not ok]
    print("RESULT %s %d/%d" % ("PASS" if not bad else "FAIL", len(results) - len(bad), len(results)))
    return 1 if bad else 0


def first_diff(want, got):
    w, g = want.splitlines(), got.splitlines()
    for i in range(max(len(w), len(g))):
        x = w[i] if i < len(w) else "<eof>"
        y = g[i] if i < len(g) else "<eof>"
        if x != y:
            return "line %d: want %r got %r" % (i + 1, x, y)
    return "identical lines, different endings"


if __name__ == "__main__":
    sys.exit(main())
