#!/usr/bin/env python3
"""N01-2-3: check that a stub font backend traps UNSUPPORTED for every
declared function and never returns.

Reads the declarations from include/tirol/font_backend.h (`op: NAME` markers)
and include/fontconfig/fontconfig.h (`fc: FcName` markers), builds the stub
with a generated host harness (CC, default cc), calls each function with zero
arguments in its own process and requires:
  - death by SIGTRAP or SIGILL (__builtin_trap), never a normal return;
  - stderr exactly `TIROL UNSUPPORTED font_<what>\\n`, <what> matching
    [0-9a-z_]{1,32} less the `font_` prefix (T0 UNSUPPORTED shape);
  - the stub defines nothing beyond the declared functions.

Usage: stubcheck.py [STUB.c]    prints one line per function, exit 1 on any failure.
"""
import os, re, resource, signal, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
INC = os.path.join(HERE, "include")
STUB = os.path.join(HERE, "stub", "font_backend_stub.c")
HEADERS = [os.path.join(INC, "tirol", "font_backend.h"), os.path.join(INC, "fontconfig", "fontconfig.h")]
WHAT_RX = re.compile(r"[0-9a-z_]{1,32}")
# Typedefs in include/tirol/font_backend.h that are pointers (no `*` in the declaration).
POINTER_TYPEDEFS = {"TirolFontObject", "TirolFontRef"}
DECL_RX = re.compile(r"^(?P<ret>[A-Za-z_][\w ]*?[\s*]+)(?P<name>[A-Za-z_]\w*)\((?P<args>[^)]*)\);\s*/\* (?P<kind>op|fc): (?P<tag>\w+) \*/")


def no_core():
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))  # each trap would otherwise dump core


def snake(fc_name):
    return "fc_" + re.sub(r"(?<!^)(?=[A-Z])", "_", fc_name[2:]).lower()


def declarations():
    """[(name, what, nargs, returns)] with returns one of void/pointer/value."""
    out = []
    for h in HEADERS:
        with open(h) as f:
            for line in f:
                m = DECL_RX.match(line.strip())
                if not m:
                    if re.search(r"/\* (op|fc): ", line):
                        raise ValueError("unparsed marker line in %s: %s" % (h, line.strip()))
                    continue
                args = m["args"].strip()
                n = 0 if args in ("", "void") else args.count(",") + 1
                ret = m["ret"].strip()
                pointer = ret.endswith("*") or ret in POINTER_TYPEDEFS
                kind = "pointer" if pointer else "void" if ret == "void" else "value"
                what = m["tag"] if m["kind"] == "op" else snake(m["tag"])
                if m["kind"] == "fc" and m["tag"] != m["name"]:
                    raise ValueError("fc marker %s on %s" % (m["tag"], m["name"]))
                out.append((m["name"], what, n, kind))
    return out


def harness(decls):
    lines = ["#include <tirol/font_backend.h>", "#include <fontconfig/fontconfig.h>",
             "#include <stdio.h>", "#include <string.h>",
             "#ifdef __linux__", "#include <sys/prctl.h>", "#endif",
             "int main(int argc, char **argv) {", "  if (argc != 2) return 2;",
             "#ifdef __linux__",
             "  prctl(PR_SET_DUMPABLE, 0, 0, 0, 0); /* no core dump per trap (a piped core_pattern ignores RLIMIT_CORE 0) */",
             "#endif"]
    for name, _w, n, _k in decls:
        call = "%s(%s)" % (name, ", ".join(["0"] * n))
        lines.append('  if (!strcmp(argv[1], "%s")) { %s; fputs("RETURNED\\n", stdout); return 0; }' % (name, call))
    lines += ["  return 3;", "}"]
    return "\n".join(lines) + "\n"


def check(stub=STUB, verbose=True):
    decls = declarations()
    fails = []
    cc = os.environ.get("HOST_CC", "cc")
    with tempfile.TemporaryDirectory() as t:
        h = os.path.join(t, "harness.c")
        with open(h, "w") as f:
            f.write(harness(decls))
        exe = os.path.join(t, "harness")
        r = subprocess.run([cc, "-std=c11", "-w", "-I", INC, h, stub, "-o", exe], capture_output=True, text=True)
        if r.returncode:
            return ["BUILD stub: " + (r.stderr.strip().splitlines() or ["?"])[0]]
        obj = os.path.join(t, "stub.o")
        subprocess.run([cc, "-std=c11", "-w", "-I", INC, "-c", stub, "-o", obj], check=True)
        nm = subprocess.run(["nm", "-g", "--defined-only", obj], capture_output=True, text=True, check=True).stdout
        defined = {l.split()[-1] for l in nm.splitlines() if l.strip()}
        extra = sorted(defined - {d[0] for d in decls})
        if extra:
            fails.append("EXTRA stub defines undeclared %s" % ",".join(extra))
        for name, what, _n, _k in decls:
            if not WHAT_RX.fullmatch(what) or len("font_" + what) > 32:
                fails.append("%s: what token font_%s does not fit [0-9a-z_]{1,32}" % (name, what))
            r = subprocess.run([exe, name], capture_output=True, text=True, timeout=30, preexec_fn=no_core)
            want = "TIROL UNSUPPORTED font_%s\n" % what
            if "RETURNED" in r.stdout or r.returncode >= 0:
                msg = "%s: returned a value instead of trapping (exit %d)" % (name, r.returncode)
            elif -r.returncode not in (signal.SIGTRAP, signal.SIGILL):
                msg = "%s: died by signal %d, not a trap" % (name, -r.returncode)
            elif r.stderr != want:
                msg = "%s: stderr %r, want %r" % (name, r.stderr, want)
            else:
                msg = None
            if msg:
                fails.append(msg)
            if verbose:
                print("%-52s %s" % (name, "FAIL " + msg if msg else "traps UNSUPPORTED font_" + what))
    return fails


def mutant(stub_src, name, kind):
    """The stub with `name` returning a plausible answer instead of trapping."""
    body = {"void": "return;", "pointer": "return 0;", "value": "return 12;"}[kind]
    rx = re.compile(r"(\b%s\([^)]*\)\s*\{[^}]*?)UNSUPPORTED\(\"\w+\"\);" % re.escape(name))
    out, n = rx.subn(lambda m: m.group(1) + body, stub_src)
    if n != 1:
        raise ValueError("cannot mutate " + name)
    return out


def main():
    fails = check(sys.argv[1] if len(sys.argv) > 1 else STUB)
    for f in fails:
        print("REJECT " + f)
    print("stubcheck: %s" % ("FAIL" if fails else "ok"))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
