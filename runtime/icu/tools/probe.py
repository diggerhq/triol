#!/usr/bin/env python3
"""Build, run and grade the R04 probe (probe/probe.c).

  probe.py link                 arm64 Mach-O probe linked against the built
                                libicucore; every ICU call must bind to it
  probe.py host [--data DIR]    build the probe against build/host and run it;
                                prints the probe output
  probe.py grade OUT [--expect FILE]
                                compare a probe output with the expected vector
                                (default vectors/probe-candidate.tsv); keys that
                                differ are listed, exit 1 on any difference

Reference: vectors/probe-mac.tsv is the Mac's output when someone has run
  cc -o probe runtime/icu/probe/probe.c -licucore && ./probe > probe-mac.tsv
on the reference Mac (no Mac here: see README "Evidence"). Original Tirol code.
"""
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import build  # noqa: E402

PROBE = os.path.join(build.ICU, "probe", "probe.c")
LIB = os.path.join(build.BUILD, "root", build.INSTALL_NAME.lstrip("/"))
# libSystem symbols the probe itself calls (its own C library use, not ICU's).
PROBE_LIBC = ["_printf", "_putchar", "_snprintf", "___stack_chk_fail", "___stack_chk_guard"]


def link():
    clang, lld = build.tool("clang", "TIROL_CLANG"), build.tool("ld64.lld", "TIROL_LD64")
    res = build.run([clang, "-print-resource-dir"]).strip()
    out = os.path.join(build.BUILD, "probe-arm64")
    obj = out + ".o"
    build.run([clang, f"--target={build.TARGET}", "-nostdinc", "-isystem",
               os.path.join(res, "include"), "-isystem", build.SHIM, "-Os", "-c", PROBE,
               "-o", obj])
    tbd = os.path.join(build.BUILD, "tbd", "probe-libSystem.tbd")
    with open(tbd, "w") as f:
        f.write(build.tbd(build.LIBSYSTEM, PROBE_LIBC, "1351"))
    build.run([lld, "-execute", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
               "-adhoc_codesign", "-o", out, obj, LIB, tbd])
    info = build.run([build.tool("llvm-objdump", "TIROL_OBJDUMP"), "--macho", "--dyld-info", out])
    rows = [l.split() for l in info.splitlines() if " bind " in l]
    icu = [r[-1] for r in rows if r[-2] == "libicucore"]
    other = [r[-2:] for r in rows if r[-2] not in ("libicucore", "libSystem")]
    used = build.run([build.tool("llvm-objdump", "TIROL_OBJDUMP"), "--macho",
                      "--dylibs-used", out])
    print(used.strip())
    print(f"probe binds {len(icu)} symbols to libicucore: {' '.join(sorted(icu))}")
    if other or len(icu) < 30:
        print("PROBE_LINK: unexpected binds", other)
        return 1
    return 0


def host(data):
    out = os.path.join(build.BUILD, "probe-host")
    ar = os.path.join(build.BUILD, "host", "libicucore-host.a")
    cc = os.environ.get("TIROL_HOST_CC", "cc")
    build.run([cc, "-O1", "-Wall", "-o", out, PROBE, ar, "-lstdc++", "-lm", "-lpthread", "-ldl"])
    env = dict(os.environ, ICU_DATA=data, TZ="UTC")
    r = subprocess.run([out], capture_output=True, text=True, env=env)
    sys.stdout.write(r.stdout)
    return r.returncode


def parse(text):
    d = {}
    for line in text.splitlines():
        k, _, v = line.partition("\t")
        d[k] = v
    return d


def grade(path, expect):
    got, want = parse(open(path).read()), parse(open(expect).read())
    diff = sorted(k for k in set(got) | set(want) if got.get(k) != want.get(k))
    for k in diff:
        print(f"DIFF {k}: got {got.get(k)!r} want {want.get(k)!r}")
    print(f"{'pass' if not diff else 'fail'}: {len(want) - len(diff)}/{len(want)} keys match "
          f"{os.path.relpath(expect, build.ICU)}")
    return 1 if diff else 0


def main(argv):
    if argv[:1] == ["link"]:
        return link()
    if argv[:1] == ["host"]:
        data = argv[argv.index("--data") + 1] if "--data" in argv else \
            os.path.join(build.BUILD, "root", build.DATA_DIR.lstrip("/"))
        return host(data)
    if argv[:1] == ["grade"] and len(argv) >= 2:
        exp = argv[argv.index("--expect") + 1] if "--expect" in argv else \
            os.path.join(build.VEC, "probe-candidate.tsv")
        return grade(argv[1], exp)
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
