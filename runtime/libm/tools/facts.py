#!/usr/bin/env python3
"""Writes facts/exports.json: the Darwin libsystem_m export set L12 targets. Original, Apache-2.0.

The names are interface facts from the public macOS math.h, fenv.h and complex.h
declarations (arm64, where long double is binary64), written down by the model that
authored L12 (decisions row 9), not copied from an SDK. They are unverified against a
Mac export capture (I03/A09). `kind`:
  impl         implemented; `by` names the symbol that implements it (the same entry
               point, exported under both names with ld64 -alias) or null if its own code
  unsupported  exported trap: movz x16,#index; brk #0x4c12 (T0 UNSUPPORTED)
"""
import json
import os
import sys

C99 = ("acos asin atan cos sin tan acosh asinh atanh cosh sinh tanh exp exp2 expm1 log "
       "log10 log2 log1p logb cbrt sqrt erf erfc lgamma tgamma ceil floor nearbyint rint "
       "round trunc atan2 hypot pow fmod remainder copysign nextafter fdim fmax fmin fma "
       "ldexp scalbn scalbln ilogb lrint lround llrint llround frexp modf remquo nan "
       "nexttoward").split()
DOUBLE_ONLY = "j0 j1 jn y0 y1 yn scalb".split()          # no l variant on Darwin
DARWIN = ("__exp10 __sinpi __cospi __tanpi __sincos_stret __sincospi_stret "
          "lgamma_r").split()
CLASSIFY = "__fpclassify __isfinite __isinf __isnan __isnormal __signbit".split()
FENV = ("feclearexcept fegetexceptflag feraiseexcept fesetexceptflag fetestexcept "
        "fegetround fesetround fegetenv feholdexcept fesetenv feupdateenv").split()
COMPLEX = ("cabs carg cimag creal conj cproj cacos casin catan ccos csin ctan cacosh casinh "
           "catanh ccosh csinh ctanh cexp clog cpow csqrt").split()


def main(out):
    ex = []

    def add(name, kind, by=None, group=""):
        ex.append({"sym": "_" + name, "kind": kind, "by": ("_" + by) if by else None, "group": group})

    for n in C99 + DARWIN:
        f = n + "f" if not n.endswith("_stret") and n != "lgamma_r" else (
            n.replace("_stret", "f_stret") if n.endswith("_stret") else "lgammaf_r")
        add(n, "impl", group="c99" if n in C99 else "darwin")
        add(f, "impl", group="c99" if n in C99 else "darwin")
        if n in C99:
            # binary64 long double: the l variant is the double entry point, except
            # nexttoward (double, long double) which is nextafter.
            add(n + "l", "impl", "nextafter" if n == "nexttoward" else n, group="c99")
        elif n == "lgamma_r":
            add("lgammal_r", "impl", "lgamma_r", group="darwin")
    # nexttoward(double, long double) is nextafter on binary64; nexttowardf keeps its own code.
    # __exp10/__exp10f are musl's exp10/exp10f (not exported under those names).
    for e in ex:
        if e["sym"] == "_nexttoward":
            e["by"] = "_nextafter"
        if e["sym"] in ("___exp10", "___exp10f"):
            e["by"] = "_" + e["sym"][3:]
        # musl's lgamma_r, lgammaf_r and signgam are weak_alias names (tools/build.py
        # turns weak_alias into an assembler .set), so they are not aliased here.
    for n in DOUBLE_ONLY:
        add(n, "impl", group="c99-xsi")
        if n not in ("jn", "yn", "j0", "j1", "y0", "y1"):
            add(n + "f", "impl", group="c99-xsi")
    for n in ("j0", "j1", "jn", "y0", "y1", "yn"):
        add(n + "f", "impl", group="c99-xsi")
    for n in CLASSIFY:
        add(n + "f", "impl", group="darwin")
        add(n + "d", "impl", group="darwin")
        add(n + "l", "impl", n + "d", group="darwin")
    add("__math_errhandling", "impl", group="darwin")
    add("signgam", "impl", group="c99-xsi")
    for n in FENV:
        add(n, "impl", group="fenv")
    add("_FE_DFL_ENV", "impl", group="fenv")
    for n in COMPLEX:
        for s in ("", "f", "l"):
            add(n + s, "unsupported", group="complex")
    ex.sort(key=lambda e: e["sym"])
    idx = 0
    for e in ex:
        if e["kind"] == "unsupported":
            e["index"] = idx
            idx += 1
    doc = {"v": 0, "install_name": "/usr/lib/system/libsystem_m.dylib",
           "source": "public macOS SDK math.h/fenv.h/complex.h declarations (arm64), written from "
                     "the model's knowledge (decisions row 9); not copied from an SDK; unverified "
                     "against a Mac export capture (I03/A09)",
           "trap": {"insn": "brk #0x4c12", "selector": "x16 = index"},
           "exports": ex}
    with open(out, "w") as f:
        f.write(json.dumps(doc, indent=1) + "\n")
    print(len(ex), "exports,", idx, "unsupported")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), "../facts/exports.json"))
