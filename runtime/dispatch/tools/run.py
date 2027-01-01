#!/usr/bin/env python3
"""R02 runner: build libdispatch (guest objects and the Mach-O dylib), check the dylib's
exports and imports against vectors/interfaces.json, then run every test program on the
K01-based QEMU guest over many seeds and compare with vectors/<test>.expected.

  python3 -I tools/run.py [--out DIR] [--seeds N] [--only TEST] [--wq-one] [--timeout S]
  python3 -I tools/run.py --mutant no-barrier-wait [--out DIR] [--seeds N]

--wq-one runs dispatch_concur on the guest built with the `wq-one` feature (a workqueue
pool capped at one thread): the negative control, which must deadlock and time out.
--mutant NAME builds the library from a copy of src/ with one check removed (MUTANTS)
and requires the named test to fail with a CHECK failure in at least one seed.
Set R02_CLANG_RESOURCE if clang lacks its builtin headers (some Nix wrappers).
Apache-2.0, original code."""
import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
INSTALL_NAME = "/usr/lib/system/libdispatch.dylib"
RES = ["-resource-dir", os.environ["R02_CLANG_RESOURCE"]] if os.environ.get("R02_CLANG_RESOURCE") else []
COMMON = ["-O2", "-march=armv8-a", "-ffreestanding", "-fno-builtin", "-nostdlib", "-fno-stack-protector",
          "-ffixed-x18", "-fno-exceptions", "-fno-unwind-tables", "-fno-asynchronous-unwind-tables",
          "-mgeneral-regs-only", "-mstrict-align", "-fblocks", "-Wall", "-Wextra", "-Werror"]
LIB_FLAGS = ["-fvisibility=hidden", "-I", os.path.join(HERE, "include"), "-I", os.path.join(HERE, "src")]
GUEST_DIR = os.path.join(HERE, "build")
# name: (expected end code, seeds; None = --seeds)
TESTS = {
    "dispatch_swift": (0, None),
    "dispatch_timer": (0, None),
    "crash_assert": (81, 3),
    "crash_timer": (81, 3),
    "dispatch_queue": (0, None),
    "dispatch_concur": (0, None),
    "dispatch_group": (0, None),
    "dispatch_sema": (0, None),
    "dispatch_apply": (0, None),
    "dispatch_barrier": (0, None),
    "dispatch_suspend": (0, None),
    "dispatch_sync": (0, None),
    "dispatch_main": (0, None),
    "dispatch_context": (0, None),
    "dispatch_blocks": (0, None),
    "dispatch_once": (0, None),
    "unsupported_after": (80, 3),
    "crash_group_leave": (81, 3),
}
# name: (source file, line removed, test that must catch it)
MUTANTS = {
    # pump() lets a barrier (or a serial item) start while non-barrier items still run.
    "no-barrier-wait": ("queue.c", "    if (excl && q->running) break;\n", "dispatch_barrier"),
}
results = []


def step(name, ok, detail=""):
    results.append((name, ok))
    print(("PASS " if ok else "FAIL ") + name + (": " + detail if detail else ""), flush=True)
    return ok


def run(cmd):
    p = subprocess.run(cmd, capture_output=True, text=True)
    if p.returncode:
        step("build " + os.path.basename(cmd[-1]), False, (p.stderr + p.stdout)[-1500:])
        print("RESULT FAIL")
        sys.exit(1)
    return p.stdout


def input_hash():
    h = hashlib.sha256()
    for d in ["include", "src", "tests", "qemu/src", "vectors", "tools"]:
        for root, _, files in sorted(os.walk(os.path.join(HERE, d))):
            for f in sorted(files):
                p = os.path.join(root, f)
                h.update(os.path.relpath(p, HERE).encode() + b"\0" + open(p, "rb").read())
    return h.hexdigest()


def guest(feature):
    tdir = os.path.join(GUEST_DIR, "qemu-" + feature if feature else "qemu")
    cmd = ["cargo", "+1.90.0", "build", "--locked", "--offline", "--target", "aarch64-unknown-none-softfloat",
           "--target-dir", tdir]
    if feature:
        cmd += ["--features", feature]
    p = subprocess.run(cmd, cwd=os.path.join(HERE, "qemu"), capture_output=True, text=True)
    if p.returncode:
        step("build guest " + (feature or "default"), False, p.stderr[-1500:])
        print("RESULT FAIL")
        sys.exit(1)
    return os.path.join(tdir, "aarch64-unknown-none-softfloat/debug/tirol-r02-qemu")


def build_dylib(out):
    """The library as a Darwin arm64 dylib: what a Mach-O program would load. Its
    undefined symbols are the interfaces it needs from the rest of the system."""
    objs = []
    for c in sorted(os.listdir(os.path.join(HERE, "src"))):
        if not c.endswith(".c"):
            continue
        o = os.path.join(out, "macho-" + c + ".o")
        run(["clang", "--target=arm64-apple-macos14"] + RES + COMMON + LIB_FLAGS +
            ["-c", os.path.join(HERE, "src", c), "-o", o])
        objs.append(o)
    lib = os.path.join(out, "libdispatch.dylib")
    run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0", "-dylib",
         "-install_name", INSTALL_NAME, "-compatibility_version", "1.0.0", "-current_version", "1.0.0",
         "-undefined", "dynamic_lookup", "-o", lib] + objs)
    symbols = run(["llvm-nm", "-gU", lib]).splitlines()
    kinds = {line.split()[-1]: line.split()[-2] for line in symbols if line.strip()}
    exports = sorted(kinds)
    data = {"__dispatch_source_type_timer", "__dispatch_main_q", "__dispatch_queue_attr_concurrent"}
    wrong = {name: kind for name, kind in kinds.items()
             if kind not in ({"S", "D", "R"} if name in data else {"T"})}
    step("dylib data and function kinds", not wrong, str(wrong))
    imports = sorted(l.split()[-1] for l in run(["llvm-nm", "-u", lib]).splitlines() if l.strip())
    dis = run(["llvm-objdump", "-d", "--no-show-raw-insn", lib])
    svcs = len(re.findall(r"\bsvc\s+#0x80\b", dis))
    return lib, exports, imports, svcs


def build_guest_objs(out, src=None):
    src = src or os.path.join(HERE, "src")
    objs = []
    for c in sorted(os.listdir(src)):
        if c.endswith(".c"):
            o = os.path.join(out, "elf-" + c + ".o")
            run(["clang", "--target=aarch64-none-elf"] + RES + COMMON + LIB_FLAGS +
                ["-c", os.path.join(src, c), "-o", o])
            objs.append(o)
    return objs


def build_prog(out, name, libobjs, seeds):
    d = os.path.join(out, name)
    os.makedirs(d, exist_ok=True)
    with open(os.path.join(d, "gen.h"), "w") as f:
        f.write("#define SEEDS %d\n" % seeds)
    inc = ["-I", os.path.join(HERE, "include"), "-I", os.path.join(HERE, "tests"),
           "-I", os.path.join(HERE, "tests/stubs"), "-I", d]
    objs = []
    srcs = [os.path.join(HERE, "tests/stubs", s) for s in sorted(os.listdir(os.path.join(HERE, "tests/stubs")))
            if s.endswith(".c")] + [os.path.join(HERE, "tests", name + ".c")]
    for s in srcs:
        o = os.path.join(d, os.path.basename(s) + ".o")
        run(["clang", "--target=aarch64-none-elf"] + RES + COMMON + inc + ["-c", s, "-o", o])
        objs.append(o)
    elf = os.path.join(d, name + ".elf")
    run(["ld.lld", "-static", "-nostdlib", "-T", os.path.join(HERE, "tests/stubs/link.ld"), "-o", elf]
        + objs + libobjs)
    return elf


def qemu(guest_bin, elf, timeout):
    cmd = ["qemu-system-aarch64", "-M", "virt", "-cpu", "max", "-accel", "tcg", "-smp", "1", "-m", "512M",
           "-nographic", "-monitor", "none", "-serial", "stdio", "-nic", "none", "-no-reboot",
           "-kernel", guest_bin, "-device", "loader,file=%s" % elf]
    t0 = time.time()
    try:
        p = subprocess.run(cmd, capture_output=True, timeout=timeout)
        return p.stdout.decode("ascii", "replace").replace("\r\n", "\n"), False, time.time() - t0
    except subprocess.TimeoutExpired as e:
        return (e.stdout or b"").decode("ascii", "replace").replace("\r\n", "\n"), True, time.time() - t0


def judge(serial, expected, seeds, end_code):
    lines, stats = {}, {}
    for l in serial.splitlines():
        m = re.match(r"R02 STAT s=(\d+) (.*)", l)
        if m:
            stats[int(m.group(1))] = dict(kv.split("=", 1) for kv in m.group(2).split())
            continue
        m = re.match(r"R02 s=(\d+) (.*)", l)
        if m:
            lines.setdefault(int(m.group(1)), []).append(m.group(2))
    if "R02 END unclean=0" not in serial:
        return False, "no clean END line", stats
    for s in range(seeds):
        got = lines.get(s, [])
        if got != expected:
            for i in range(max(len(got), len(expected))):
                x = expected[i] if i < len(expected) else "<eof>"
                y = got[i] if i < len(got) else "<eof>"
                if x != y:
                    return False, "seed %d line %d: want %r got %r" % (s, i + 1, x, y), stats
        st = stats.get(s)
        if not st or int(st["end"]) != end_code or st["clean"] != "true":
            return False, "seed %d stat %r" % (s, st), stats
    return True, "", stats


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(HERE, "build/run"))
    ap.add_argument("--seeds", type=int, default=100)
    ap.add_argument("--only")
    ap.add_argument("--timeout", type=int, default=300)
    ap.add_argument("--wq-one", action="store_true")
    ap.add_argument("--mutant", choices=sorted(MUTANTS))
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    print("input sha256 " + input_hash())

    if a.mutant:
        fname, line, test = MUTANTS[a.mutant]
        msrc = os.path.join(a.out, "mutant-src")
        os.makedirs(msrc, exist_ok=True)
        for c in os.listdir(os.path.join(HERE, "src")):
            text = open(os.path.join(HERE, "src", c)).read()
            if c == fname:
                if text.count(line) != 1:
                    step("mutant %s applies" % a.mutant, False, "line not found once in src/" + fname)
                    print("RESULT FAIL")
                    sys.exit(1)
                text = text.replace(line, "")
            open(os.path.join(msrc, c), "w").write(text)
        elf = build_prog(a.out, test, build_guest_objs(a.out, msrc), a.seeds)
        serial, timed_out, secs = qemu(guest(None), elf, a.timeout)
        with open(os.path.join(a.out, test + ".serial"), "w") as f:
            f.write(serial)
        fails = sorted({int(m.group(1)) for m in re.finditer(r"R02 s=(\d+) FAIL line", serial)})
        caught = [l for l in serial.splitlines() if re.match(r"R02 s=\d+ FAIL line", l)][:3]
        print("\n".join(caught))
        ok = not timed_out and "R02 END" in serial and len(fails) > 0
        step("mutant %s: %s fails in %d/%d seeds" % (a.mutant, test, len(fails), a.seeds), ok,
             "timed_out=%s after %.0fs" % (timed_out, secs))
        print("RESULT " + ("PASS" if ok else "FAIL"))
        sys.exit(0 if ok else 1)

    if a.wq_one:
        g = guest("wq-one")
        elf = build_prog(a.out, "dispatch_concur", build_guest_objs(a.out), 1)
        serial, timed_out, secs = qemu(g, elf, a.timeout)
        tail = [l for l in serial.splitlines() if l.startswith("R02")][-3:]
        print("\n".join(tail))
        ok = timed_out and "ALL_BLOCKED" in serial and "PASS dispatch_concur" not in serial
        step("negative wq-one dispatch_concur deadlocks (timeout %ds)" % a.timeout, ok,
             "timed_out=%s after %.0fs" % (timed_out, secs))
        print("RESULT " + ("PASS" if ok else "FAIL"))
        sys.exit(0 if ok else 1)

    lib, exports, imports, svcs = build_dylib(a.out)
    want = json.load(open(os.path.join(HERE, "vectors/interfaces.json")))
    step("dylib exports match interfaces.json (%d)" % len(exports), exports == want["exports"],
         "extra %s missing %s" % (sorted(set(exports) - set(want["exports"])),
                                  sorted(set(want["exports"]) - set(exports))))
    step("dylib imports match interfaces.json (%d)" % len(imports), imports == want["imports"],
         "extra %s missing %s" % (sorted(set(imports) - set(want["imports"])),
                                  sorted(set(want["imports"]) - set(imports))))
    print("dylib sha256 %s svc_sites=%d" % (hashlib.sha256(open(lib, "rb").read()).hexdigest(), svcs))

    g = guest(None)
    libobjs = build_guest_objs(a.out)
    for name, (end, seeds) in TESTS.items():
        if a.only and name != a.only:
            continue
        seeds = seeds or a.seeds
        elf = build_prog(a.out, name, libobjs, seeds)
        expected = open(os.path.join(HERE, "vectors", name + ".expected")).read().splitlines()
        serial, timed_out, secs = qemu(g, elf, a.timeout)
        with open(os.path.join(a.out, name + ".serial"), "w") as f:
            f.write(serial)
        if timed_out:
            tail = [l for l in serial.splitlines() if l.startswith("R02")][-4:]
            step("guest %s" % name, False, "timeout after %.0fs; last: %s" % (secs, " | ".join(tail)))
            continue
        ok, why, stats = judge(serial, expected, seeds, end)
        sw = sum(int(s.get("switches", 0)) for s in stats.values())
        wq = max([int(s.get("wq_threads", 0)) for s in stats.values()] or [0])
        step("guest %s seeds=%d end=%d switches=%d max_wq_threads=%d %.0fs" % (name, seeds, end, sw, wq, secs),
             ok, why)
    bad = [n for n, ok in results if not ok]
    print("RESULT " + ("PASS" if not bad else "FAIL (%d)" % len(bad)))
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
