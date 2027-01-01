#!/usr/bin/env python3
"""K04-2 blocked-state replay. No diagnostic image is eligible for execution."""
import argparse
import hashlib
import json
from pathlib import Path
import runpy
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
START = ROOT / "runtime/start"
PINS = {
    "dispatch": "86d99d5887ebddabafa394971c397d4779d06501",
    "libpthread": "af357169d3d8585817ec390da8c3783804ee28ca",
}
CASES = {
    "dispatch_after": "_dispatch_after",
    "dispatch_timer": "_dispatch_source_set_event_handler",
    "dispatch_read": "__dispatch_source_type_read",
    "dispatch_deadname": "__dispatch_source_type_mach_recv",
}


def require(ok, detail):
    if not ok:
        raise SystemExit(f"Unexpected result: {detail}")


def run(*args, rc=0, cwd=ROOT):
    p = subprocess.run(args, cwd=cwd, text=True, stdout=subprocess.PIPE,
                       stderr=subprocess.STDOUT, timeout=180)
    require(p.returncode == rc, f"{args} exited {p.returncode}\n{p.stdout}")
    return p.stdout.strip()


def archive(out, ref, *paths):
    with tempfile.TemporaryFile() as f:
        subprocess.run(["git", "archive", ref, *paths], cwd=ROOT, stdout=f, check=True)
        f.seek(0)
        subprocess.run(["tar", "-x", "-C", out], stdin=f, check=True)


def control(out):
    archive(out, "HEAD", *("kernel/" + k for k in
                            ("kevent-ext", "events", "vfs", "memory", "mach")))
    k = out / "kernel/kevent-ext"
    cmd = ["cargo", "test", "--locked", "--offline", "--features", "std",
           "--test", "dispatch"]
    baseline = run(*cmd, cwd=k)
    require("test result: ok. 6 passed" in baseline, baseline)
    print(baseline.split("running 6 tests")[-1])
    path = k / "src/engine.rs"
    src = path.read_text()
    for old, new in [
        ("drop_port_wake: bool,", "drop_timer_wake: bool,\n    drop_port_wake: bool,"),
        ("drop_port_wake: cfg!", "drop_timer_wake: true,\n            drop_port_wake: cfg!"),
        ("self.fire(i, now);\n            self.activate(i, wake);",
         """self.fire(i, now);
            if self.drop_timer_wake {
                self.drop_timer_wake = false;
                continue;
            }
            self.activate(i, wake);"""),
    ]:
        require(src.count(old) == 1, old)
        src = src.replace(old, new)
    path.write_text(src)
    test = "dispatch_after_on_the_workq"
    log = run(*cmd, "--", "--exact", test, cwd=k, rc=101)
    require(f"test {test} ... FAILED" in log and "a workqueue thread at the deadline" in log, log)
    print("K04 host mutant:", test, "FAILED: a workqueue thread at the deadline")


def prepare(out):
    importer = ROOT / "policy/imports/imports.py"
    dest = "third_party/libdispatch"
    print(run("python3", "-I", importer, "--root", out, "import", HERE / "import.json",
              "--dest", dest))
    result = run("python3", "-I", importer, "--root", out, "check", dest)
    require("3e0d12b2ef7f061dfebde770dcfa71e92fe07492c3596093d05a9f76ff62e6d2" in result, result)
    for name, pin in PINS.items():
        if subprocess.call(["git", "cat-file", "-e", pin], cwd=ROOT):
            run("git", "fetch", "--no-tags", "origin", pin)
        archive(out, pin, "runtime/" + name)
        builder = runpy.run_path(str(out / "runtime" / name / "tools/run.py"))
        if name == "dispatch":
            builder["build_dylib"](str(out))
        else:
            builder["build"](str(out), None)
        print(name, pin)
    for sub in ("guest", "fixtures"):
        run("sh", START / sub / "build.sh", out)
    run("cargo", "build", "--locked", "--offline", "--bin", "tstart",
        "--target-dir", out / "target", cwd=START)
    return out / dest / "tests"


def plan(out, exe, libs, fixture=False):
    main = "/bin/" + exe.name
    cmd = [out / "target/debug/tstart", "--main", main, "--out", out,
           "--interp", f"/usr/lib/dyld={out}/dyld", "--interp-slide", "0x300000000",
           "--store-va", "0x500000000", "--handoff-va", "0x580000000",
           "--stack-top", "0x600000000", "--arg", main]
    for (path, file), slide in zip([(main, exe), *libs.items()],
                                   [0x100000000, 0x200000000, 0x210000000, 0x220000000]):
        cmd += ["--image", f"{path}={file}", "--slide", f"{path}={hex(slide)}"]
    log = run(*cmd, rc=0 if fixture else 1)
    if fixture:
        require((out / "launch.bin").stat().st_size > 0, log)
        print("C05 fixture prepared")
    else:
        refusal = json.loads(log)
        require(refusal["status"] == "unsupported" and
                refusal["reason"] == "flat_lookup_ordinal", log)
        print(log)


def probe(out, tests):
    libs = {"/usr/lib/libSystem.B.dylib": out / "libSystem.B.dylib"}
    plan(out, out / "c05prog", {**libs, "/usr/lib/libc05fix.dylib": out / "libc05fix.dylib"}, True)
    dispatch = out / "libdispatch.dylib"
    libs.update({"/usr/lib/system/libdispatch.dylib": dispatch,
                 "/usr/lib/system/libsystem_pthread.dylib": out / "libsystem_pthread.dylib"})
    for symbol in ("_dispatch_time", "_dispatch_after"):
        dis = run("llvm-objdump", "--disassemble-symbols=" + symbol, dispatch)
        require("_r02_unsupported" in dis, dis)
        print(symbol, "references _r02_unsupported")
    inc = out / "include"
    for h in """stdio.h unistd.h stdlib.h assert.h libkern/OSAtomic.h Block.h errno.h
                mach/error.h CoreFoundation/CoreFoundation.h string.h sys/types.h
                fcntl.h dispatch/private.h mach/mach.h""".split():
        (inc / h).parent.mkdir(parents=True, exist_ok=True)
        (inc / h).touch()
    cc = ["clang", "--target=arm64-apple-macos14", "-ffreestanding", "-nostdinc",
          "-isystem", run("clang", "-print-resource-dir") + "/include", "-fblocks",
          "-I", out / "runtime/dispatch/include", "-I", tests]
    for helper, header in [("bsdtests", "crt_externs.h"), ("dispatch_test", "sys/poll.h")]:
        log = run(*cc, "-I", inc, "-include", HERE / "probe.h", "-fsyntax-only",
                  tests / (helper + ".c"), rc=1)
        require(f"'{header}' file not found" in log, log)
        print(helper, "blocked on", header)
    for name, symbol in CASES.items():
        src, obj, exe = tests / (name + ".c"), out / (name + ".o"), out / name
        print(name, hashlib.sha256(src.read_bytes()).hexdigest())
        raw = run(*cc, "-fsyntax-only", src, rc=1)
        header = next(line.split("fatal error: ")[1] for line in raw.splitlines() if "fatal error:" in line)
        require("file not found" in header, raw)
        print(header)
        run(*cc, "-I", inc, "-include", HERE / "probe.h", "-c", src, "-o", obj)
        require(symbol in run("llvm-nm", "-u", obj).split(), symbol)
        ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
              "-pagezero_size", "0x4000", "--error-limit=0", "-o", exe, obj, *libs.values()]
        errors = run(*ld, rc=1)
        missing = sorted(s.split("undefined symbol: ")[1] for s in errors.splitlines()
                         if "undefined symbol: " in s)
        require("_dispatch_test_start" in missing and "_test_stop" in missing, errors)
        require((symbol in missing) == (name != "dispatch_after"), errors)
        print("strict link missing:", " ".join(missing))
        # Diagnostic only: ask the actual launcher how it handles unbound imports.
        run(*ld, "-undefined", "dynamic_lookup")
        plan(out, exe, libs)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--controls", action="store_true", help="expect the recorded blockers")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        control(work)
        probe(work, prepare(work))
    print("BLOCKED: no upstream QEMU launches; guest mutant untested")
    raise SystemExit(0 if args.controls else 2)
