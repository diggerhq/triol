#!/usr/bin/env python3
"""C04 build, inspection, planning and guest-run check. Original, Apache-2.0. Stdlib only.

  python3 -I tools/run.py [--out DIR] [--write-vectors] [--lib-src PATH]

Steps (each prints PASS/FAIL; exit 0 only if all pass):
  build      assemble and link the guest library twice; bytes must be identical
  inspect    llvm-objdump: dylib, install name, no dependencies, no undefined
             symbols, exact export set
  abi        A02 decoder on each export's words; numbers equal spec/arm64/facts.json
  plan       A12 tplan resolves the demo executable's imports by install name at two
             slides; missing symbol, wrong install name and absent library fail
  guest      QEMU virt TCG runs the library bytes at EL0 against the fake kernel at
             both slides; the serial transcript must equal vectors/v0.txt
  inventory  jq imports (A03) minus the library's exports -> inventory/*.json
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = os.path.dirname(os.path.dirname(HERE))
INSTALL_NAME = "/usr/lib/libSystem.B.dylib"
EXPORTS = ["___chkstk_darwin", "___error", "__exit", "_exit", "_getpid", "_write"]
STUBS = {"_write": "bsd.nr.write", "_getpid": "bsd.nr.getpid", "_exit": "bsd.nr.exit"}
SLIDES = [0x48000000, 0x4C000000]
EXE_SLIDE = 0x50000000
TARGET = "arm64-apple-macos14.0"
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


def link_lib(src, out, obj, install_name=INSTALL_NAME):
    run(["clang", "--target=" + TARGET, "-c", src, "-o", obj])
    run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0", "-dylib",
         "-install_name", install_name, "-compatibility_version", "1.0.0",
         "-current_version", "1.0.0", "-o", out, obj])


def link_exe(src, lib, out, obj):
    run(["clang", "--target=" + TARGET, "-O1", "-fno-stack-protector", "-c", src, "-o", obj])
    run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
         "-pagezero_size", "0x4000", "-o", out, obj, lib])


def tplan(args):
    exe = os.path.join(ROOT, "runtime/plan/target/debug/tplan")
    if not os.path.exists(exe):
        run(["cargo", "build", "--locked", "-q", "--bin", "tplan"], cwd=os.path.join(ROOT, "runtime/plan"))
    p = subprocess.run([exe] + args, capture_output=True, text=True)
    return p.returncode, json.loads(p.stdout) if p.stdout.strip() else None


def plan_args(exe, lib, slide):
    return ["--main", "/bin/c04demo", "--image", "/bin/c04demo=" + exe,
            "--image", INSTALL_NAME + "=" + lib,
            "--slide", "/bin/c04demo=0x%x" % EXE_SLIDE, "--slide", INSTALL_NAME + "=0x%x" % slide]


def objdump(*args):
    return run(["llvm-objdump", "--macho"] + list(args))


def exports_trie(lib):
    out = objdump("--exports-trie", lib)
    return {m.group(2): int(m.group(1), 16) for m in re.finditer(r"^0x([0-9A-Fa-f]+)\s+(\S+)$", out, re.M)}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(HERE, "build"))
    ap.add_argument("--lib-src", default=os.path.join(HERE, "src/libsystem.S"))
    ap.add_argument("--write-vectors", action="store_true")
    ap.add_argument("--no-pin", action="store_true", help="skip the pinned-bytes steps (mutants.py)")
    ap.add_argument("--timeout", type=float, default=20.0)
    a = ap.parse_args()
    out = a.out
    os.makedirs(out, exist_ok=True)
    P = lambda *p: os.path.join(out, *p)
    tools = {t: (run([t, "--version"]).splitlines() or ["?"])[0] for t in ["clang", "ld64.lld", "llvm-objdump"]}
    tools["qemu-system-aarch64"] = run(["qemu-system-aarch64", "--version"]).splitlines()[0]

    # build -----------------------------------------------------------------
    lib = P("libSystem.B.dylib")
    try:
        link_lib(a.lib_src, lib, P("libsystem.o"))
        link_exe(os.path.join(HERE, "tests/demo.c"), lib, P("c04demo"), P("demo.o"))
    except subprocess.CalledProcessError as e:
        step("build", False, (e.stderr or "").strip().splitlines()[-1][:200] if e.stderr else str(e))
        print("RESULT FAIL")
        return 1
    step("build", True)
    # Same file name in another directory: lld uses the output name as the ad-hoc
    # code-signature identifier.
    os.makedirs(P("again"), exist_ok=True)
    link_lib(a.lib_src, P("again", "libSystem.B.dylib"), P("again", "libsystem.o"))
    step("build_reproducible", sha(lib) == sha(P("again", "libSystem.B.dylib")), sha(lib))
    exe = P("c04demo")
    missing = P("c04demo_missing")
    # The negative demo needs printf at static link time: link against a throwaway
    # library that exports it, then plan against the real library.
    with tempfile.TemporaryDirectory() as td:
        s = os.path.join(td, "p.S")
        with open(s, "w") as f:
            f.write(".globl _printf\n_printf: ret\n")
        stub = os.path.join(td, "libSystem.B.dylib")
        link_lib(s, stub, os.path.join(td, "p.o"))
        link_exe(os.path.join(HERE, "tests/demo_missing.c"), stub, missing, P("demo_missing.o"))
    wrong = P("libWrongName.dylib")
    link_lib(a.lib_src, wrong, P("libsystem.wrong.o"), install_name="/usr/lib/libother.dylib")

    # inspect ---------------------------------------------------------------
    hdr = objdump("--private-headers", lib)
    step("inspect_dylib_arm64_all", re.search(r"MH_MAGIC_64\s+ARM64\s+ALL\s+0x00\s+DYLIB", hdr) is not None)
    step("inspect_install_name", re.search(r"cmd LC_ID_DYLIB\n.*\n\s+name " + re.escape(INSTALL_NAME) + r" ", hdr) is not None)
    deps = [l for l in re.findall(r"cmd (LC_\w+)", hdr) if l in
            ("LC_LOAD_DYLIB", "LC_LOAD_WEAK_DYLIB", "LC_REEXPORT_DYLIB", "LC_LAZY_LOAD_DYLIB",
             "LC_LOAD_UPWARD_DYLIB", "LC_LOAD_DYLINKER", "LC_RPATH")]
    step("inspect_no_dependencies", not deps, ",".join(deps))
    step("inspect_noundefs", "NOUNDEFS" in hdr and "NO_REEXPORTED_DYLIBS" in hdr)
    undef = run(["llvm-nm", "-u", lib]).split()
    step("inspect_nm_no_undefined", not undef, " ".join(undef))
    trie = exports_trie(lib)
    step("inspect_exact_exports", sorted(trie) == EXPORTS, " ".join(sorted(trie)))
    nm = run(["llvm-nm", "-m", "--defined-only", lib])
    ext = sorted(re.findall(r"\) external (\S+)$", nm, re.M))
    step("inspect_nm_agrees_with_trie", ext == EXPORTS, " ".join(ext))
    sect = re.search(r"sectname __text\n\s+segname __TEXT\n\s+addr 0x([0-9a-f]+)\n\s+size 0x([0-9a-f]+)", hdr)
    text_start, text_size = int(sect.group(1), 16), int(sect.group(2), 16)
    errno_static = int(re.search(r"^([0-9a-f]+) \(__DATA,__data\) non-external \(was a private external\) _tirol_errno_main$", nm, re.M).group(1), 16)

    # abi: decode the words of each export with A02's independent decoder ------------
    sys.path.insert(0, os.path.join(ROOT, "spec/arm64"))
    import decode  # noqa: E402  (A02, spec/arm64/decode.py)
    facts = {f["id"]: f for f in json.load(open(os.path.join(ROOT, "spec/arm64/facts.json")))["facts"]}
    with open(lib, "rb") as f:
        image = f.read()

    def words(addr, n):  # __TEXT fileoff 0 == vmaddr 0 (checked via the plan below)
        return [int.from_bytes(image[addr + 4 * i: addr + 4 * i + 4], "little") for i in range(n)]

    def check_stub(sym, fid):
        w = words(trie[sym], 3)
        nr = facts[fid]["value"]
        ok = decode.decode(w[0]) == {"op": "movz", "rd": 16, "imm": nr}
        ok = ok and decode.decode(w[1]) == {"op": "svc", "imm": 0x80}
        if sym == "_exit":
            # BRK #imm (not in A02's decoder): exit never returns.
            return ok and (w[2] & 0xFFE0001F) == 0xD4200000, "x16=%d svc #0x80 brk" % nr
        d2 = decode.decode(w[2])
        ok = ok and d2["op"] == "b.cond" and d2["cond"] == "hs"  # carry set -> error tail
        ok = ok and decode.decode(words(trie[sym] + 12, 1)[0]) == {"op": "ret", "rn": 30}
        return ok, "x16=%d svc #0x80 b.hs cerror; ret" % nr

    for sym, fid in STUBS.items():
        try:
            ok, detail = check_stub(sym, fid)
        except (decode.DecodeError, KeyError) as e:
            ok, detail = False, "%s: %s" % (type(e).__name__, e)
        step("abi_" + sym, ok, detail + " (fact %s)" % fid)
    step("abi_exit_alias", trie.get("_exit") is not None and trie.get("_exit") == trie.get("__exit"))

    # plan: install-name resolution through A12 --------------------------------------
    plans = []
    for slide in SLIDES:
        rc, pl = tplan(plan_args(exe, lib, slide))
        binds = {x["symbol"]: int(x["value"], 16) for x in (pl or {}).get("fixups", []) if x["kind"] == "bind"}
        ok = rc == 0 and pl["status"] == "ok" and sorted(binds) == EXPORTS and all(
            binds[s] == slide + trie[s] for s in binds)
        libimg = [i for i in pl["images"] if i["path"] == INSTALL_NAME][0] if ok else None
        step("plan_resolves_slide_0x%x" % slide, ok, json.dumps({k: hex(v) for k, v in sorted(binds.items())}))
        plans.append((slide, binds, libimg))
    rc, pl = tplan(["--main", "/bin/c04demo", "--image", "/bin/c04demo=" + missing,
                    "--image", INSTALL_NAME + "=" + lib, "--slide", "/bin/c04demo=0x%x" % EXE_SLIDE,
                    "--slide", INSTALL_NAME + "=0x%x" % SLIDES[0]])
    step("plan_rejects_missing_symbol", rc == 1 and pl["reason"] == "unresolved_symbol"
         and pl["detail"].startswith("_printf "), json.dumps(pl))
    rc, pl = tplan(plan_args(exe, wrong, SLIDES[0]))
    step("plan_rejects_wrong_install_name", rc == 1 and pl["reason"] == "install_name_mismatch",
         json.dumps(pl))
    rc, pl = tplan(["--main", "/bin/c04demo", "--image", "/bin/c04demo=" + exe,
                    "--slide", "/bin/c04demo=0x%x" % EXE_SLIDE])
    step("plan_rejects_absent_library", rc == 1 and pl["reason"] == "missing_dylib",
         json.dumps(pl))

    # guest: QEMU runs the library bytes at EL0 --------------------------------------
    b02 = json.load(open(os.path.join(ROOT, "kernel/bsd/vectors/v0.json")))
    rows = []
    for st in b02["steps"]:
        i, o = st["in"], st["out"]
        if o["outcome"] != "resume" or int(i["x16"], 16) not in (4, 20):
            continue
        c, rx0 = o["c"], int(o["x0"], 16)
        want_ret = 0xFFFFFFFFFFFFFFFF if c else rx0
        want_errno = (rx0 & 0xFFFFFFFF) if c else 777
        rows.append((int(i["x16"], 16), int(i["x0"], 16), int(i["x1"], 16), int(i["x2"], 16), c, rx0, want_ret, want_errno))
    with open(os.path.join(HERE, "vectors/v0.txt")) as f:
        expected = f.read()
    transcripts = []
    for slide, binds, libimg in plans:
        if libimg is None:
            step("guest_slide_0x%x" % slide, False, "no plan")
            continue
        g = P("guest-%x" % slide)
        os.makedirs(g, exist_ok=True)
        h = ["/* generated by tools/run.py */", "#define LIB_BASE 0x%xul" % slide]
        for s in EXPORTS:
            h.append("#define ADDR_%s 0x%xul" % (s.lstrip("_") if s != "__exit" else "_exit", binds[s]))
        h.append("#define ADDR___error 0x%xul" % binds["___error"])
        h.append("#define LIB_TEXT_START 0x%xul" % (slide + text_start))
        h.append("#define LIB_TEXT_END 0x%xul" % (slide + text_start + text_size))
        h.append("#define ERRNO_STATIC 0x%xul" % (slide + errno_static))
        h.append("struct b02row { u64 x16, x0, x1, x2, c, rx0, want_ret, want_errno; };")
        h.append("#define B02_ROWS %d" % len(rows))
        h.append("static const struct b02row b02[] = {")
        h += ["  {0x%x, 0x%x, 0x%x, 0x%x, %d, 0x%x, 0x%xul, %d}," % r for r in rows]
        h.append("};")
        with open(os.path.join(g, "gen.h"), "w") as f:
            f.write("\n".join(h) + "\n")
        cflags = ["clang", "--target=aarch64-none-elf", "-ffreestanding", "-fno-builtin", "-nostdlib",
                  "-mgeneral-regs-only", "-mstrict-align", "-ffixed-x18", "-fno-pic", "-O1",
                  "-fno-stack-protector", "-I", os.path.join(HERE, "harness"), "-I", g, "-c"]
        objs = []
        for src in ["boot.S", "kernel.c", "driver.c"]:
            o = os.path.join(g, src + ".o")
            run(cflags + [os.path.join(HERE, "harness", src), "-o", o])
            objs.append(o)
        elf = os.path.join(g, "harness.elf")
        run(["ld.lld", "-T", os.path.join(HERE, "harness/link.ld"), "-o", elf] + objs)
        loaders = []
        for seg in libimg["segments"]:
            fo, fs, va = int(seg["fileoff"], 16), int(seg["filesize"], 16), int(seg["va"], 16)
            if fs == 0 or seg["name"] == "__LINKEDIT":
                continue
            blob = os.path.join(g, "seg" + seg["name"] + ".bin")
            with open(blob, "wb") as f:
                f.write(image[fo:fo + fs])
            loaders += ["-device", "loader,file=%s,addr=0x%x,force-raw=on" % (blob, va)]
        cmd = ["qemu-system-aarch64", "-M", "virt", "-cpu", "cortex-a57", "-m", "512", "-nographic",
               "-monitor", "none", "-serial", "stdio", "-nic", "none", "-no-reboot", "-kernel", elf] + loaders
        try:
            p = subprocess.run(cmd, capture_output=True, timeout=a.timeout)
            serial = p.stdout.decode("ascii", "replace").replace("\r\n", "\n")
            qerr = p.stderr.decode("ascii", "replace").strip()
        except subprocess.TimeoutExpired as e:
            serial = (e.stdout or b"").decode("ascii", "replace") + "C04 HOST TIMEOUT\n"
            qerr = (e.stderr or b"").decode("ascii", "replace").strip()
        start = serial.find("C04 K BOOT")
        serial = serial[start:] if start >= 0 else serial
        with open(os.path.join(g, "serial.txt"), "w") as f:
            f.write(serial)
        transcripts.append(serial)
        if a.write_vectors:
            with open(os.path.join(HERE, "vectors/v0.txt"), "w") as f:
                f.write(serial)
            expected = serial
        ok = serial == expected
        detail = "" if ok else first_diff(expected, serial)
        if not ok and qerr:
            detail += "; qemu stderr: " + " | ".join(qerr.splitlines()[-3:])[:300]
        step("guest_slide_0x%x" % slide, ok, detail)
    step("guest_slides_identical", len(transcripts) == 2 and transcripts[0] == transcripts[1])

    # inventory -------------------------------------------------------------------
    inv = inventory(trie)
    path = os.path.join(HERE, "inventory/jq-1.8.2-macos-arm64.unresolved.json")
    text = json.dumps(inv, indent=1, sort_keys=True) + "\n"
    if a.write_vectors:
        with open(path, "w") as f:
            f.write(text)
    with open(path) as f:
        step("inventory_current", f.read() == text, "%d imports, %d resolved, %d unresolved" % (
            inv["counts"]["imports"], inv["counts"]["resolved"], inv["counts"]["unresolved"]))

    # pinned bytes: only comparable with the same LLVM release --------------------------
    pin_path = os.path.join(HERE, "vectors/v0.json")
    pin = {"v": 0, "note": "Pinned outputs of tools/run.py. Library bytes are compared only when "
           "clang reports the same version; the transcript is compared on every run.",
           "install_name": INSTALL_NAME, "clang": tools["clang"],
           "lib_sha256": sha(lib), "exports": {k: "0x%x" % v for k, v in sorted(trie.items())},
           "errno_static": "0x%x" % errno_static, "b02_rows": len(rows),
           "transcript_sha256": hashlib.sha256(expected.encode()).hexdigest(),
           "inventory_sha256": hashlib.sha256(text.encode()).hexdigest()}
    if a.write_vectors:
        with open(pin_path, "w") as f:
            f.write(json.dumps(pin, indent=1) + "\n")
    old = pin if a.no_pin else json.load(open(pin_path))
    same = {k: old.get(k) == pin[k] for k in pin}
    if not a.no_pin:
        step("pinned_exports_and_vectors", all(same[k] for k in
             ("install_name", "exports", "errno_static", "b02_rows", "transcript_sha256", "inventory_sha256")))
    if a.no_pin:
        print("SKIPPED pinned steps (--no-pin)")
    elif old.get("clang") == pin["clang"]:
        step("pinned_library_bytes", same["lib_sha256"], pin["lib_sha256"])
    else:
        print("SKIPPED pinned_library_bytes: pinned with %r, running %r" % (old.get("clang"), pin["clang"]))

    summary = {"v": 0, "lib_sha256": sha(lib), "demo_sha256": sha(exe), "tools": tools,
               "steps": [{"name": n, "ok": ok} for n, ok in results]}
    with open(P("result.json"), "w") as f:
        json.dump(summary, f, indent=1)
    bad = [n for n, ok in results if not ok]
    print("RESULT %s %d/%d" % ("PASS" if not bad else "FAIL", len(results) - len(bad), len(results)))
    return 1 if bad else 0


def first_diff(want, got):
    w, g = want.splitlines(), got.splitlines()
    for i in range(max(len(w), len(g))):
        a = w[i] if i < len(w) else "<eof>"
        b = g[i] if i < len(g) else "<eof>"
        if a != b:
            return "line %d: want %r got %r" % (i + 1, a, b)
    return "identical lines, different endings"


def inventory(trie):
    a03 = json.load(open(os.path.join(ROOT, "research/targets/inventory/jq-1.8.2-macos-arm64.json")))
    c02 = {i["symbol"]: i for i in json.load(open(os.path.join(
        ROOT, "spec/dynamic/profile/jq-1.8.2-macos-arm64.json")))["imports"]}
    items = []
    for imp in sorted(a03["imports"], key=lambda x: x["name"]):
        n = imp["name"]
        c = c02.get(n, {})
        items.append({"symbol": n, "lib_ordinal": imp["lib_ordinal"], "weak": imp["weak"],
                      "family": c.get("family"), "c02_status": c.get("status"),
                      "c02_blockers": sorted(b.get("provider", "") for b in c.get("blockers", [])),
                      "c04": "exported" if n in trie else "unresolved"})
    res = [i for i in items if i["c04"] == "exported"]
    fam = {}
    for i in items:
        if i["c04"] == "unresolved":
            fam[i["family"]] = fam.get(i["family"], 0) + 1
    return {"v": 0, "target": "jq-1.8.2-macos-arm64", "target_sha256": a03["sha256"],
            "provider": INSTALL_NAME, "library_exports": sorted(trie),
            "note": "Every strong import not exported by the guest library fails the whole load "
                    "in A12 (unresolved_symbol). Nothing is stubbed.",
            "counts": {"imports": len(items), "resolved": len(res), "unresolved": len(items) - len(res)},
            "unresolved_by_family": dict(sorted(fam.items(), key=lambda kv: (-kv[1], kv[0] or ""))),
            "imports": items}


if __name__ == "__main__":
    sys.exit(main())
