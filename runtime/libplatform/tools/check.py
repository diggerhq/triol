"""L06-1 check: build libsystem_platform.dylib and libplatform_core.a, inspect them,
resolve the demanded names, run the host vectors and mutants under qemu-aarch64, and
(with --guest WORK) the C06 guest run. Apache-2.0, original code.

Every step prints PASS/FAIL <name>; the last line is RESULT PASS or RESULT FAIL."""
import argparse
import hashlib
import importlib.util
import os
import re
import resource
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = os.path.dirname(os.path.dirname(HERE))
SRC = os.path.join(HERE, "src")
TESTS = os.path.join(HERE, "tests")
INSTALL_NAME = "/usr/lib/system/libsystem_platform.dylib"
KERNEL = "/usr/lib/system/libsystem_kernel.dylib"
MACHO = ["--target=arm64-apple-macos14"]
FLAGS = ["-O2", "-ffreestanding", "-fno-builtin", "-nostdlib", "-fno-stack-protector", "-ffixed-x18",
         "-fno-exceptions", "-fno-unwind-tables", "-fno-asynchronous-unwind-tables", "-Wall", "-Wextra",
         "-Werror", "-I", SRC]
HOST = ["--target=aarch64-linux-gnu", "-mcpu=apple-m1", "-mno-outline-atomics", "-fno-pic"]
CORE = ["mem.c", "sync.c", "setjmp.S", "sys.S"]            # imports nothing
EXT = ["simple.c", "signal.c", "alloc.c", "sigtramp.S"]     # imports libsystem_kernel
KERNEL_IMPORTS = {"___error", "___mmap", "___munmap", "___sigaction", "___sigreturn", "___write_nocancel"}
SIGTRAP = 5
results = []


def step(name, ok, detail=""):
    results.append((name, ok))
    print(("PASS " if ok else "FAIL ") + name + (": " + detail if detail else ""), flush=True)
    return ok


def run(cmd, **kw):
    return subprocess.run([str(c) for c in cmd], check=True, capture_output=True, text=True, **kw).stdout


def sha(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def l04_dylib(out):
    """L04's libsystem_kernel.dylib, built by L04's own build() (link input only)."""
    spec = importlib.util.spec_from_file_location("l04run", os.path.join(ROOT, "runtime/libsystem_kernel/tools/run.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod.build(out, None)


def compile_all(out, names, target, defs=()):
    os.makedirs(out, exist_ok=True)
    objs = []
    for n in names:
        src = os.path.join(SRC, n) if os.path.exists(os.path.join(SRC, n)) else os.path.join(TESTS, n)
        o = os.path.join(out, n + ".o")
        relax = ["-Wno-error"] if defs else []  # a mutant may leave a helper unused
        run(["clang"] + target + FLAGS + relax + list(defs) + ["-c", src, "-o", o])
        objs.append(o)
    return objs


def build_macho(out, kernel, defs=(), unexport=()):
    """Returns (dylib, core archive)."""
    objs = compile_all(out, CORE + EXT, MACHO, defs)
    core = os.path.join(out, "libplatform_core.a")
    if os.path.exists(core):
        os.remove(core)
    run(["llvm-ar", "rcD", core] + objs[:len(CORE)])
    lib = os.path.join(out, "libsystem_platform.dylib")
    extra = []
    for name in unexport:
        extra += ["-unexported_symbol", name]
    run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0", "-dylib",
         "-install_name", INSTALL_NAME, "-compatibility_version", "1.0.0", "-current_version", "1.0.0",
         "-no_uuid", "-o", lib] + objs + [kernel] + extra)
    return lib, core


def build_host(out, defs=()):
    names = CORE[:-1] + EXT + ["host.c", "sys_fake.c", "jmp_probe.S"]  # sys.S -> fake
    objs = compile_all(out, names, HOST, defs)
    exe = os.path.join(out, "host")
    run(["ld.lld", "-static", "-e", "_start", "-o", exe] + objs)
    return exe


def no_core():
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))


def qemu(exe, *args, timeout=300):
    p = subprocess.run(["qemu-aarch64", exe] + list(args), capture_output=True, text=True,
                       timeout=timeout, preexec_fn=no_core)
    return p.returncode, p.stdout


def host_results(exe):
    """Lines in the vectors/host.txt format."""
    rc, out = qemu(exe, "all")
    lines = [l for l in out.splitlines() if l.startswith(("PASS ", "FAIL "))]
    _, names = qemu(exe, "list-traps")
    for name in names.split():
        rc, out = qemu(exe, "trap", name)
        reason = [l for l in out.splitlines() if l.startswith("TRAP ")]
        if rc == -SIGTRAP and len(reason) == 1:
            lines.append("trap %s %s" % (name, reason[0]))
        else:
            lines.append("notrap %s rc=%d %s" % (name, rc, out.strip().replace("\n", " | ")[:80]))
    return lines


def exports(lib):
    text = run(["llvm-objdump", "--macho", "--exports-trie", lib])
    return {m.group(1) for m in re.finditer(r"^\s*0x[0-9A-Fa-f]+\s+(\S+)", text, re.M)}


def names(path):
    with open(path) as f:
        return [l.strip() for l in f if l.strip() and not l.startswith("#")]


def missing_from(lib, wanted):
    have = exports(lib)
    return sorted(n for n in wanted if n not in have)


def link_refs(out, lib, wanted):
    """Real link of an object that references every wanted name; returns ld's complaint."""
    asm = os.path.join(out, "refs.s")
    with open(asm, "w") as f:
        f.write(".section __DATA,__data\n.p2align 3\n")
        for n in wanted:
            f.write(".quad %s\n" % n)
    obj = os.path.join(out, "refs.o")
    run(["clang"] + MACHO + ["-c", asm, "-o", obj])
    p = subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0", "-dylib",
                        "-o", os.path.join(out, "refs.dylib"), obj, lib], capture_output=True, text=True)
    return p.returncode, sorted(set(re.findall(r"undefined symbol: (\S+)", p.stderr)))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(HERE, "build"))
    ap.add_argument("--guest", help="C06 work dir with images/ and objects/ (see check.sh)")
    a = ap.parse_args()
    out = a.out
    P = lambda *p: os.path.join(out, *p)
    shutil.rmtree(out, ignore_errors=True)
    for t in ["clang", "ld64.lld", "qemu-aarch64"]:
        print("# " + (run([t, "--version"]).splitlines() or ["?"])[0])

    # build -------------------------------------------------------------------------
    try:
        kernel = l04_dylib(P("l04"))
        lib, core = build_macho(P("macho"), kernel)
        lib2, core2 = build_macho(P("again"), kernel)
        host = build_host(P("host"))
    except subprocess.CalledProcessError as e:
        step("build", False, ((e.stderr or "") + (e.stdout or "")).strip()[-400:])
        print("RESULT FAIL")
        return 1
    step("build", True)
    step("build_reproducible", sha(lib) == sha(lib2) and sha(core) == sha(core2), sha(lib))

    # inspect -----------------------------------------------------------------------
    hdr = run(["llvm-objdump", "--macho", "--private-headers", lib])
    step("inspect_dylib_arm64", re.search(r"MH_MAGIC_64\s+ARM64\s+ALL\s+0x00\s+DYLIB", hdr) is not None)
    step("inspect_install_name",
         re.search(r"cmd LC_ID_DYLIB\n.*\n\s+name " + re.escape(INSTALL_NAME) + r" ", hdr) is not None)
    deps = re.findall(r"cmd (LC_LOAD_DYLIB|LC_LOAD_WEAK_DYLIB|LC_REEXPORT_DYLIB|LC_LAZY_LOAD_DYLIB|"
                      r"LC_LOAD_UPWARD_DYLIB)\n.*\n\s+name (\S+)", hdr)
    step("inspect_depends_only_on_libsystem_kernel", deps == [("LC_LOAD_DYLIB", KERNEL)], str(deps))
    undef = set(run(["llvm-nm", "-u", lib]).split())
    step("inspect_imports_are_kernel_facts", undef == KERNEL_IMPORTS, " ".join(sorted(undef ^ KERNEL_IMPORTS)))
    needed = {l.split()[-1] for l in run(["llvm-nm", "-u", core]).splitlines() if l.strip() and not l.endswith(":")}
    defined = {l.split()[-1] for l in run(["llvm-nm", "-U", core]).splitlines() if l.strip() and not l.endswith(":")}
    step("inspect_core_archive_imports_nothing", not (needed - defined), " ".join(sorted(needed - defined)))

    # resolve -----------------------------------------------------------------------
    lists = {"libsystem_c": names(os.path.join(HERE, "imports/libsystem_c.txt")),
             "jq_memory": names(os.path.join(HERE, "imports/jq-memory.txt")),
             "e04_demand": names(os.path.join(HERE, "imports/e04-demand.txt"))}
    step("import_lists_sizes", [len(v) for v in lists.values()] == [40, 8, 23],
         str({k: len(v) for k, v in lists.items()}))
    for k, v in lists.items():
        miss = missing_from(lib, v)
        step("resolve_" + k, not miss, "missing " + " ".join(miss) if miss else "%d names" % len(v))
    everything = sorted(set(sum(lists.values(), [])))
    rc, undefs = link_refs(P("macho"), lib, everything)
    step("resolve_link_all_demanded", rc == 0 and not undefs, " ".join(undefs))
    core_have = {l.split()[-1] for l in run(["llvm-nm", "-gU", core]).splitlines() if l.strip() and not l.endswith(":")}
    miss = sorted(set(lists["jq_memory"]) - core_have)
    step("resolve_core_archive_jq_memory", not miss, " ".join(miss))

    # Negative: an image missing one export is named by the resolve check.
    for removed, lst in [("_memset_pattern16", "jq_memory"), ("__platform_strlcat", "libsystem_c")]:
        mlib, _ = build_macho(P("unexport" + removed), kernel, unexport=[removed])
        miss = missing_from(mlib, lists[lst])
        rc, undefs = link_refs(P("unexport" + removed), mlib, everything)
        step("negative_removed_export_named_%s" % removed.lstrip("_"),
             miss == [removed] and undefs == [removed], "resolve names %s; link names %s" % (miss, undefs))

    # host vectors ------------------------------------------------------------------
    got = host_results(host)
    want = names(os.path.join(HERE, "vectors/host.txt"))
    for line in got:
        if not line.startswith(("PASS ", "trap ")):
            print("# " + line)
    step("host_vectors", got == want,
         "%d lines; diff: %s" % (len(got), sorted(set(got) ^ set(want))[:6]) if got != want else "%d lines" % len(got))

    # mutants: each must fail the vector that names its bug --------------------------
    for define, vector in [("L06_1_MUTANT_MEMMOVE_FORWARD", "FAIL memmove_overlap_dst_above_src"),
                           ("L06_1_MUTANT_UNLOCK_ANY_OWNER", "notrap unfair_unlock_non_owner_traps"),
                           ("L06_1_MUTANT_LONGJMP_ZERO", "FAIL longjmp_zero_returns_one")]:
        mexe = build_host(P("mutant", define), ["-D" + define])
        mgot = host_results(mexe)
        hit = [l for l in mgot if l.startswith(vector + (":" if l.startswith("FAIL") else " "))]
        step("mutant_" + define[len("L06_1_MUTANT_"):].lower(), bool(hit), hit[0][:120] if hit else "not detected")

    # C06 guest ---------------------------------------------------------------------
    if a.guest:
        _, mcore = build_macho(P("guest-mutant"), kernel, ["-DL06_1_MUTANT_MEMMOVE_FORWARD"])
        p = subprocess.run([sys.executable, "-I", os.path.join(TESTS, "guest.py"), a.guest, core, mcore],
                           capture_output=True, text=True)
        print(p.stdout.rstrip())
        if p.returncode:
            print("\n".join("# " + l for l in p.stderr.strip().splitlines()[-40:]))
        step("guest", p.returncode == 0)
    else:
        print("SKIPPED guest: no --guest work dir")

    ok = all(r for _, r in results)
    print("RESULT " + ("PASS" if ok else "FAIL"))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
