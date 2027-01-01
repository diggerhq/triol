#!/usr/bin/env python3
"""L06 runner: build the libpthread dylib, inspect it, check it against the Darwin facts,
then run the EL0 test programs on the QEMU guest at two slides over many seeds.

  python3 -I tools/run.py [--out DIR] [--mutant mutex-sig] [--seeds N] [--slides ...]

Without --mutant every step must pass (RESULT PASS, exit 0). With --mutant the library is
built with the negative-control define; check.sh then requires the guest steps to FAIL.
Apache-2.0, original code."""
import argparse
import hashlib
import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = os.path.dirname(os.path.dirname(HERE))
INSTALL_NAME = "/usr/lib/system/libsystem_pthread.dylib"
TARGET = "arm64-apple-macos14"
SLIDES = [0x48000000, 0x4C000000]
MUTANTS = {"mutex-sig": "-DL06_MUTANT_MUTEX_SIG"}
CFLAGS = ["-O2", "-march=armv8-a", "-ffreestanding", "-fno-builtin", "-nostdlib", "-fno-stack-protector",
          "-ffixed-x18", "-fno-exceptions", "-fno-unwind-tables", "-fno-asynchronous-unwind-tables",
          "-mgeneral-regs-only", "-mstrict-align", "-fvisibility=hidden", "-Wall", "-Wextra", "-Werror"]
PROG_CFLAGS = ["--target=aarch64-none-elf", "-march=armv8-a", "-ffreestanding", "-fno-builtin", "-nostdlib",
               "-mgeneral-regs-only", "-mstrict-align", "-ffixed-x18", "-fno-pic", "-O1",
               "-fno-stack-protector", "-Wall", "-Wextra", "-Werror"]
GUEST = os.path.join(HERE, "build/qemu/aarch64-unknown-none-softfloat/debug/tirol-l06-qemu")
PROGRAMS = {  # name: (source, seeds, expected end code)
    "prog": ("tests/prog.c", None, 0),
    "unsupported": ("tests/unsupported.c", 3, 80),
}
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


def build(out, mutant):
    os.makedirs(out, exist_ok=True)
    objs = []
    extra = [MUTANTS[mutant]] if mutant else []
    for c in ["sys.c", "sync.c", "pthread.c"]:
        o = os.path.join(out, c + ".o")
        run(["clang", "--target=" + TARGET] + CFLAGS + extra +
            ["-I", os.path.join(HERE, "include"), "-I", os.path.join(HERE, "src"),
             "-c", os.path.join(HERE, "src", c), "-o", o])
        objs.append(o)
    lib = os.path.join(out, "libsystem_pthread.dylib")
    run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0", "-dylib",
         "-install_name", INSTALL_NAME, "-compatibility_version", "1.0.0",
         "-current_version", "1.0.0", "-o", lib] + objs)
    return lib


def objdump(*args):
    return run(["llvm-objdump", "--macho"] + list(args))


def segments(hdr):
    segs = []
    for m in re.finditer(r"cmd LC_SEGMENT_64\n.*?segname (\S+)\n\s+vmaddr 0x([0-9a-f]+)\n\s+vmsize 0x([0-9a-f]+)\n"
                         r"\s+fileoff (\d+)\n\s+filesize (\d+)\n\s+maxprot (\S+)\n\s+initprot (\S+)", hdr, re.S):
        segs.append({"name": m.group(1), "va": int(m.group(2), 16), "vs": int(m.group(3), 16),
                     "fo": int(m.group(4)), "fs": int(m.group(5)), "prot": m.group(7)})
    return segs


def check(cmd):
    p = subprocess.run(cmd, capture_output=True, text=True)
    if p.returncode:
        step("build " + os.path.basename(cmd[-1]), False, (p.stderr + p.stdout)[-800:])
        print("RESULT FAIL")
        sys.exit(1)


def first_diff(want, got):
    for i in range(max(len(want), len(got))):
        x = want[i] if i < len(want) else "<eof>"
        y = got[i] if i < len(got) else "<eof>"
        if x != y:
            return "line %d: want %r got %r" % (i + 1, x, y)
    return ""


def defines(path):
    src = open(path).read()
    return {m.group(1): int(m.group(2), 0) for m in
            re.finditer(r"^#define (\w+) \(?(-?0x[0-9a-fA-F]+|-?\d+)\)?\s*(?:/\*.*)?$", src, re.M)}


def guest_run(elf, loaders, timeout):
    cmd = ["qemu-system-aarch64", "-M", "virt", "-cpu", "max", "-accel", "tcg", "-smp", "1", "-m", "512M",
           "-nographic", "-monitor", "none", "-serial", "stdio", "-nic", "none", "-no-reboot",
           "-kernel", GUEST] + loaders + ["-device", "loader,file=%s" % elf]
    try:
        p = subprocess.run(cmd, capture_output=True, timeout=timeout)
        return p.stdout.decode("ascii", "replace").replace("\r\n", "\n"), False
    except subprocess.TimeoutExpired as e:
        return (e.stdout or b"").decode("ascii", "replace").replace("\r\n", "\n"), True


def judge(serial, timed_out, expected, seeds, end_code):
    """Every seed must print exactly the expected lines and end with end_code, clean."""
    lines = {}
    problems = []
    stats = {}
    for l in serial.splitlines():
        m = re.match(r"^L06 STAT s=(\d+) (.*)$", l)
        if m:
            stats[int(m.group(1))] = dict(kv.split("=", 1) for kv in m.group(2).split())
            continue
        m = re.match(r"^L06 s=(\d+) (.*)$", l)
        if m:
            lines.setdefault(int(m.group(1)), []).append(l)
        elif l.startswith("T0"):
            # Launch numbers are one-based. Keep kernel records distinct from EL0 text.
            launch = len(stats) + 1
            if launch > seeds or not re.fullmatch(r"T0 UNSUPPORTED %d [0-9a-z_]{1,32}" % launch, l):
                problems.append("unexpected record: " + l)
            lines.setdefault(launch - 1, []).append(l)
    if timed_out:
        problems.append("timeout after seed %s" % (max(stats) if stats else "none"))
    if "L06 END unclean=0" not in serial and end_code == 0:
        problems.append("no clean END")
    for sd in range(seeds):
        got = lines.get(sd, [])
        want = [line.replace("{launch}", str(sd + 1)) if line.startswith("T0 ")
                else "L06 s=%d %s" % (sd, line) for line in expected]
        if got != want:
            problems.append("seed %d: %s" % (sd, first_diff(want, got)))
            break
        st = stats.get(sd)
        if not st or st.get("end") != str(end_code) or st.get("clean") != "true":
            problems.append("seed %d: stat %s" % (sd, st))
            break
    return problems, stats


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(HERE, "build/run"))
    ap.add_argument("--mutant", choices=sorted(MUTANTS), default=None)
    ap.add_argument("--seeds", type=int, default=100)
    ap.add_argument("--slides", default=",".join("0x%x" % s for s in SLIDES))
    ap.add_argument("--timeout", type=float, default=300.0)
    a = ap.parse_args()
    out = a.out
    P = lambda *p: os.path.join(out, *p)
    slides = [int(s, 0) for s in a.slides.split(",")]
    facts = json.load(open(os.path.join(HERE, "facts/darwin-pthread.json")))

    # build -------------------------------------------------------------------------------
    try:
        lib = build(P("lib"), a.mutant)
        again = build(P("lib-again"), a.mutant)
    except subprocess.CalledProcessError as e:
        step("build", False, ((e.stderr or "") + (e.stdout or "")).strip()[-600:])
        print("RESULT FAIL")
        return 1
    step("build", True, INSTALL_NAME)
    step("build_reproducible", sha(lib) == sha(again), sha(lib))

    # inspect -----------------------------------------------------------------------------
    hdr = objdump("--private-headers", lib)
    step("inspect_dylib_arm64", re.search(r"MH_MAGIC_64\s+ARM64\s+ALL\s+0x00\s+DYLIB", hdr) is not None)
    step("inspect_install_name",
         re.search(r"cmd LC_ID_DYLIB\n.*\n\s+name " + re.escape(INSTALL_NAME) + r" ", hdr) is not None)
    deps = [l for l in re.findall(r"cmd (LC_\w+)", hdr) if l in
            ("LC_LOAD_DYLIB", "LC_LOAD_WEAK_DYLIB", "LC_REEXPORT_DYLIB", "LC_LAZY_LOAD_DYLIB",
             "LC_LOAD_UPWARD_DYLIB", "LC_LOAD_DYLINKER", "LC_RPATH")]
    step("inspect_no_dependencies", not deps, ",".join(deps))
    undef = run(["llvm-nm", "-u", lib]).split()
    step("inspect_no_undefined", not undef and "NOUNDEFS" in hdr, " ".join(undef[:10]))
    rb = objdump("--rebase", "--bind", "--lazy-bind", "--weak-bind", lib)
    fix = [l for l in rb.splitlines() if re.match(r"^__\w+\s+__\w+\s+0x", l)]
    step("inspect_no_rebase_or_bind", not fix, "; ".join(fix[:3]))
    trie = {m.group(2): int(m.group(1), 16) for m in
            re.finditer(r"^0x([0-9A-Fa-f]+)\s+(\S+)$", objdump("--exports-trie", lib), re.M)}
    want = set(facts["exports"])
    extra, missing = sorted(set(trie) - want), sorted(want - set(trie))
    step("inspect_exact_exports", not extra and not missing,
         "%d exports; extra %s missing %s" % (len(trie), extra[:5], missing[:5]))
    dis = run(["llvm-objdump", "-d", "--no-show-raw-insn", lib])
    fp = [l for l in dis.splitlines() if "\t" in l and
          re.search(r"\b[qdsvhb]\d+\b|\bfmov\b", l.split("\t", 1)[1].split(";")[0])]
    step("inspect_no_fp_simd", not fp, "; ".join(fp[:3]))

    # facts -------------------------------------------------------------------------------
    pub = defines(os.path.join(HERE, "include/l06_pthread.h"))
    intl = defines(os.path.join(HERE, "src/internal.h"))
    diffs = []
    for k, v in facts["static_sigs"].items():
        if pub.get(k) != int(v, 16):
            diffs.append(k)
    for k, v in facts["consts"].items():
        if pub.get(k) != v:
            diffs.append(k)
    for k, v in facts["internal_sigs"].items():
        if intl.get(k) != int(v, 16):
            diffs.append(k)
    for k, v in facts["tsd_slots"].items():
        if k in intl and intl[k] != v:
            diffs.append(k)
    if intl.get("TSD_OFFSET") != facts["sizes"]["tsd_offset"]:
        diffs.append("TSD_OFFSET")
    ev = {"CREATE": 1, "START": 2, "TERMINATE": 3, "DESTROY": 4}
    if facts["introspection_events"] != ev:
        diffs.append("introspection")
    step("facts_match_headers", not diffs, " ".join(diffs) or "%d numbers" % (
        len(facts["static_sigs"]) + len(facts["consts"]) + len(facts["internal_sigs"]) + len(facts["tsd_slots"])))

    # guest -------------------------------------------------------------------------------
    if not os.path.exists(GUEST):
        step("guest_built", False, GUEST)
        print("RESULT FAIL")
        return 1
    segs = segments(hdr)
    with open(lib, "rb") as f:
        image = f.read()
    rw = [s for s in segs if "w" in s["prot"]]
    transcripts = {}
    for slide in slides:
        g = P("guest-%x" % slide)
        os.makedirs(g, exist_ok=True)
        loaders = []
        for s in segs:
            if s["fs"] == 0 or s["name"] == "__LINKEDIT":
                continue
            blob = os.path.join(g, "seg" + s["name"] + ".bin")
            with open(blob, "wb") as f:
                f.write(image[s["fo"]:s["fo"] + s["fs"]])
            loaders += ["-device", "loader,file=%s,addr=0x%x,force-raw=on" % (blob, slide + s["va"])]
        with open(os.path.join(g, "syms.ld"), "w") as f:
            f.write("".join('"%s" = 0x%x;\n' % (sym[1:], slide + ad) for sym, ad in sorted(trie.items())))
        for name, (src, seeds, end_code) in PROGRAMS.items():
            seeds = seeds or a.seeds
            gh = os.path.join(g, name)
            os.makedirs(gh, exist_ok=True)
            with open(os.path.join(gh, "gen.h"), "w") as f:
                f.write("/* generated by tools/run.py */\n#define SEEDS %d\n#define LIB_NRANGES %d\n"
                        "#define LIB_RANGES %s\n" % (seeds, len(rw), ", ".join(
                            "{0x%x, 0x%x, 0x%x}" % (slide + s["va"], s["fs"], s["vs"]) for s in rw)))
            objs = []
            for c in [src, "tests/crt.c"]:
                o = os.path.join(gh, os.path.basename(c) + ".o")
                check(["clang"] + PROG_CFLAGS + ["-I", os.path.join(HERE, "include"), "-I", gh, "-c",
                                               os.path.join(HERE, c), "-o", o])
                objs.append(o)
            elf = os.path.join(gh, name + ".elf")
            check(["ld.lld", "--pic-veneer", "-T", os.path.join(HERE, "tests/link.ld"), "-o", elf] + objs +
                [os.path.join(g, "syms.ld")])
            serial, timed_out = guest_run(elf, loaders, a.timeout)
            with open(os.path.join(gh, "serial.txt"), "w") as f:
                f.write(serial)
            expected = open(os.path.join(HERE, "vectors", name + ".expected")).read().splitlines()
            problems, stats = judge(serial, timed_out, expected, seeds, end_code)
            if name == "unsupported" and not problems:
                legacy = serial.replace("T0 UNSUPPORTED 1 pthread_kill",
                                        "L06 s=0 UNSUPPORTED libpthread:pthread_kill", 1)
                rejected, _ = judge(legacy, timed_out, expected, seeds, end_code)
                step("reject_legacy_unsupported_slide_0x%x" % slide, bool(rejected))
            sw = sum(int(s.get("switches", 0)) for s in stats.values())
            step("guest_%s_slide_0x%x" % (name, slide), not problems,
                 "; ".join(problems)[:600] or "%d seeds, %d switches" % (seeds, sw))
            transcripts.setdefault(name, []).append(serial)
    for name, ts in transcripts.items():
        if len(ts) > 1:
            step("guest_%s_slides_identical" % name, all(t == ts[0] for t in ts))

    with open(P("result.json"), "w") as f:
        json.dump({"v": 0, "lib_sha256": sha(lib), "mutant": a.mutant, "seeds": a.seeds,
                   "slides": ["0x%x" % s for s in slides],
                   "steps": [{"name": n, "ok": ok} for n, ok in results]}, f, indent=1)
    bad = [n for n, ok in results if not ok]
    print("RESULT %s %d/%d" % ("PASS" if not bad else "FAIL", len(results) - len(bad), len(results)))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
