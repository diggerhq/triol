#!/usr/bin/env python3
"""L12 reference vectors. Original, Apache-2.0.

Stand-in for the Mac-built vector (I03/A09 is not available to this ticket): every expected
result is the correctly rounded value from GNU MPFR (through gmpy2) in an IEEE binary64 or
binary32 context with subnormals, or an exact rule where C99 Annex F / IEEE 754-2019 give
one. Each function gets N inputs (default 10^5): a fixed list of special values first, then
seeded pseudo-random values (uniform in a function-specific range, random normals in an
exponent window, random bit patterns). The seed is the function name, so vectors are
identical on every host and for every MPFR version (correct rounding has one answer).

Record (6 x u64, little-endian; harness/common.h `struct rec`):
  a, b, c   inputs (d0, d1, d2 bit patterns; c is also the integer argument x0)
  want      expected result bits (int results sign-extended to 64 bits)
  aux       expected second output (frexp/lgamma_r exponent or sign, modf integral part,
            remquo quotient, cos of __sincos*_stret)
  flags     R_SKIP (result unspecified), R_SKIP_AUX, R_ZS_ANY (either zero sign is fine)

  python3 -I tools/oracle.py --list          the function table
  python3 -I tools/oracle.py NAME [--n N]    summary of one function's vector
"""
import argparse
import array
import hashlib
import math
import random
import struct
import sys

import gmpy2
from gmpy2 import mpfr

N_DEFAULT = 100000
R_SKIP, R_SKIP_AUX, R_ZS_ANY = 1, 2, 4
RES = {"d": 1, "f": 2, "i": 3, "l": 4, "dd": 5, "ff": 6}
ARG_X0_C, ARG_X0_PTR = 16, 32
AUX = {None: 0, "i": 256, "d": 512, "f": 768, "quo": 1024}
CTX = {"d": gmpy2.ieee(64), "f": gmpy2.ieee(32)}
HI = gmpy2.context(precision=320, emin=-(1 << 20), emax=1 << 20)
M64 = (1 << 64) - 1


# bits <-> values --------------------------------------------------------------------------
def d2b(x):
    return struct.unpack("<Q", struct.pack("<d", x))[0]


def b2d(b):
    return struct.unpack("<d", struct.pack("<Q", b))[0]


def f2b(x):
    return struct.unpack("<I", struct.pack("<f", x))[0]


def b2f(b):
    return struct.unpack("<f", struct.pack("<I", b & 0xffffffff))[0]


def tobits(p, x):
    return d2b(x) if p == "d" else f2b(x)


def frombits(p, b):
    return b2d(b) if p == "d" else b2f(b)


def rbits(p, r):
    """mpfr already rounded in CTX[p] -> bits."""
    return tobits(p, float(r))


def rnd(p, v):
    """An exact/high-precision mpfr -> correctly rounded bits in format p."""
    gmpy2.set_context(CTX[p])
    return rbits(p, mpfr(v))


def i64(v):
    return v & M64


# inputs -----------------------------------------------------------------------------------
FMT = {"d": (11, 52), "f": (8, 23)}


def specials(p):
    e, m = FMT[p]
    w = 1 + e + m
    sign = 1 << (w - 1)
    inf = ((1 << e) - 1) << m
    maxn = inf - 1
    minn = 1 << m
    one = tobits(p, 1.0)
    base = [0, sign, inf, inf | sign, inf | (1 << (m - 1)), inf | (1 << (m - 1)) | sign, inf | 1,
            1, sign | 1, minn - 1, (minn - 1) | sign, minn, minn | sign, maxn, maxn | sign,
            one, one | sign, one - 1, one + 1]
    for v in [0.5, 1.5, 2.0, 2.5, 3.0, 0.25, 0.75, 10.0, 100.0, math.pi, math.pi / 2, math.e,
              1e-5, 0.1, 7.0, 64.0, 1e6, 1e-30]:
        b = tobits(p, v)
        base += [b, b | sign]
    return base


def sample(rng, p, lo, hi, elo, ehi):
    e, m = FMT[p]
    w = 1 + e + m
    t = rng.random()
    if t < 0.45:
        return tobits(p, rng.uniform(lo, hi))
    if t < 0.75:
        ex = rng.randint(elo, ehi)
        v = math.ldexp(1.0 + rng.random(), ex)
        if rng.random() < 0.5:
            v = -v
        try:
            return tobits(p, v)
        except OverflowError:
            return tobits(p, math.copysign(math.inf, v))
    return (rng.getrandbits(1) << (w - 1)) | (rng.randint(0, (1 << e) - 1) << m) | rng.getrandbits(m)


def inputs(spec, n):
    """List of (a, b, c) bit tuples."""
    rng = random.Random(hashlib.sha256(spec["name"].encode()).digest())
    p = spec["p"]
    doms = spec["dom"]
    nf = len(doms)
    sp = specials(p)
    out = []
    if nf == 1:
        out = [(s, 0, 0) for s in sp]
    elif nf == 2:
        small = sp[:16] + sp[19:27]
        out = [(x, y, 0) for x in small for y in small]
    else:
        small = sp[:8] + sp[15:19]
        out = [(x, y, z) for x in small for y in small for z in small]
    ints = spec.get("ints")
    if ints:  # the integer argument goes in c
        lo, hi = ints
        edge = [0, 1, -1, lo, hi, 2, -2] + list(spec.get("intedge") or [])
        sv = sp
        out = [(s, 0, i64(k)) for s in sv for k in edge[:6]]
        while len(out) < n:
            k = rng.randint(lo, hi) if rng.random() < 0.97 else rng.choice(edge)
            out.append((sample(rng, p, *doms[0]), 0, i64(k)))
        return out[:n]
    while len(out) < n:
        v = [sample(rng, p, *d) for d in doms]
        if nf == 2 and spec.get("pair"):
            v = spec["pair"](rng, p, v)
        out.append(tuple(v) + (0,) * (3 - nf))
    return out[:n]


# oracles ----------------------------------------------------------------------------------
def isnan(x):
    return x != x


def jn_(n, x):
    try:
        return gmpy2.jn(n, x)
    except TypeError:
        return gmpy2.jn(x, n)


def yn_(n, x):
    try:
        return gmpy2.yn(n, x)
    except TypeError:
        return gmpy2.yn(x, n)


def mp1(fn):
    def ev(p, a, b, c):
        return rbits(p, fn(mpfr(frombits(p, a)))), 0, 0
    return ev


def mp2(fn):
    def ev(p, a, b, c):
        return rbits(p, fn(mpfr(frombits(p, a)), mpfr(frombits(p, b)))), 0, 0
    return ev


def ev_fma(p, a, b, c):
    x, y, z = (mpfr(frombits(p, v)) for v in (a, b, c))
    return rbits(p, gmpy2.fma(x, y, z)), 0, 0


def minmax(which):
    def ev(p, a, b, c):
        x, y = frombits(p, a), frombits(p, b)
        qbit = 1 << (FMT[p][1] - 1)
        if any(isnan(frombits(p, v)) and not v & qbit for v in (a, b)):
            return a, 0, R_SKIP  # signaling NaN: C leaves it unspecified (arm64 fmaxnm quiets it)
        if isnan(x):
            return b, 0, 0
        if isnan(y):
            return a, 0, 0
        if x == 0 and y == 0 and a != b:
            return a, 0, R_ZS_ANY  # C leaves fmax(-0, +0) unspecified
        r = max(x, y) if which == "max" else min(x, y)
        return tobits(p, r), 0, 0
    return ev


def ev_fdim(p, a, b, c):
    x, y = frombits(p, a), frombits(p, b)
    if isnan(x) or isnan(y):
        return tobits(p, math.nan), 0, 0
    if x > y:
        return rbits(p, mpfr(x) - mpfr(y)), 0, 0
    return 0, 0, 0


def ev_copysign(p, a, b, c):
    w = 64 if p == "d" else 32
    s = 1 << (w - 1)
    return (a & (s - 1)) | (b & s), 0, 0


def ev_nextafter(p, a, b, c):
    x, y = frombits(p, a), frombits(p, b)
    if isnan(x) or isnan(y):
        return tobits(p, math.nan), 0, 0
    if x == y:
        return b, 0, 0
    return nextbits(p, a, y > x), 0, 0


def nextbits(p, a, up):
    w = 64 if p == "d" else 32
    s = 1 << (w - 1)
    if a & (s - 1) == 0:
        return 1 if up else s | 1
    neg = bool(a & s)
    return a + 1 if up != neg else a - 1


def ev_nexttowardf(p, a, b, c):
    x, y = b2f(a), b2d(b)
    if isnan(x) or isnan(y):
        return f2b(math.nan), 0, 0
    if x == y:
        return f2b(y), 0, 0
    return nextbits("f", a, y > x), 0, 0


def ev_scalb(p, a, b, c):
    """musl scalb semantics (POSIX obsolescent; Darwin has the same entry point)."""
    x, fn = frombits(p, a), frombits(p, b)
    if isnan(x) or isnan(fn):
        return tobits(p, math.nan), 0, 0
    if math.isinf(fn):
        if fn > 0:
            r = x * fn if x != 0 else math.nan
        else:
            r = x / -fn if not math.isinf(x) else math.nan
        return tobits(p, r), 0, 0
    if fn != math.floor(fn):
        return tobits(p, math.nan), 0, 0
    k = int(max(-65000, min(65000, fn)))
    return scale(p, x, k), 0, 0


def scale(p, x, k):
    if isnan(x) or math.isinf(x) or x == 0:
        return tobits(p, x)
    gmpy2.set_context(CTX[p])
    return rbits(p, gmpy2.mul_2exp(mpfr(x), k))


def ev_ldexp(p, a, b, c):
    k = c - (1 << 64) if c >> 63 else c
    k = max(-(1 << 31), min((1 << 31) - 1, k))
    return scale(p, frombits(p, a), k), 0, 0


def ev_scalbln(p, a, b, c):
    k = c - (1 << 64) if c >> 63 else c
    return scale(p, frombits(p, a), max(-100000, min(100000, k))), 0, 0


def ev_bessel(which):
    def ev(p, a, b, c):
        n = c - (1 << 64) if c >> 63 else c
        n = ((n + (1 << 31)) & 0xffffffff) - (1 << 31)  # int argument
        x = mpfr(frombits(p, a))
        # MPFR 4.2 can hang for negative n and large x; J_-n = (-1)^n J_n (same for Y) is exact.
        neg = n < 0 and n % 2 == 1
        r = jn_(abs(n), x) if which == "j" else yn_(abs(n), x)
        fl = R_ZS_ANY if gmpy2.is_infinite(x) else 0  # sign of the zero limit at +-inf: not fixed by C
        return rbits(p, -r if neg else r), 0, fl
    return ev


def ev_logb(p, a, b, c):
    x = frombits(p, a)
    if isnan(x):
        return a, 0, 0
    if math.isinf(x):
        return tobits(p, math.inf), 0, 0
    if x == 0:
        return tobits(p, -math.inf), 0, 0
    return tobits(p, float(ilogb(p, a))), 0, 0


INT_MIN, INT_MAX = -(1 << 31), (1 << 31) - 1


def ilogb(p, a):
    x = frombits(p, a)
    if isnan(x) or x == 0:
        return INT_MIN  # FP_ILOGB0 == FP_ILOGBNAN == INT_MIN on Darwin and musl
    if math.isinf(x):
        return INT_MAX
    return math.frexp(x)[1] - 1


def ev_ilogb(p, a, b, c):
    return i64(ilogb(p, a)), 0, 0


def ev_toint(mode):
    def ev(p, a, b, c):
        x = frombits(p, a)
        if isnan(x) or math.isinf(x):
            return 0, 0, R_SKIP
        gmpy2.set_context(CTX[p])
        r = gmpy2.rint(mpfr(x)) if mode == "rint" else gmpy2.round_away(mpfr(x))
        v = int(r)
        if not -(1 << 63) <= v < (1 << 63):
            return 0, 0, R_SKIP
        return i64(v), 0, 0
    return ev


def ev_frexp(p, a, b, c):
    x = frombits(p, a)
    if isnan(x) or math.isinf(x):
        return a, 0, R_SKIP_AUX
    if x == 0:
        return a, 0, 0
    m, e = math.frexp(x)
    return tobits(p, m), i64(e), 0


def ev_modf(p, a, b, c):
    x = frombits(p, a)
    if isnan(x):
        return a, a, 0
    if math.isinf(x):
        return tobits(p, math.copysign(0.0, x)), a, 0
    ip = math.copysign(float(math.trunc(x)), x)
    return tobits(p, math.copysign(x - ip, x)), tobits(p, ip), 0


def ev_remquo(p, a, b, c):
    x, y = mpfr(frombits(p, a)), mpfr(frombits(p, b))
    r, q = gmpy2.remquo(x, y)
    fl = R_SKIP_AUX if gmpy2.is_nan(r) else 0
    return rbits(p, r), i64(q), fl


def ev_lgamma(p, a, b, c):
    x = frombits(p, a)
    v, s = gmpy2.lgamma(mpfr(x))
    fl = 0
    if isnan(x) or math.isinf(x) or (x <= 0 and x == math.floor(x) and x != 0):
        fl = R_SKIP_AUX  # sign unspecified at poles and for NaN/inf
    return rbits(p, v), i64(s), fl


def ev_lgamma_plain(p, a, b, c):
    return rbits(p, gmpy2.lgamma(mpfr(frombits(p, a)))[0]), 0, 0


def ev_sincos(p, a, b, c):
    x = mpfr(frombits(p, a))
    return rbits(p, gmpy2.sin(x)), rbits(p, gmpy2.cos(x)), 0


# sinpi / cospi / tanpi: IEEE 754-2019 9.2 exact cases, MPFR at 320 bits otherwise ----------
def pi_eval(which, p, a):
    x = frombits(p, a)
    if isnan(x) or math.isinf(x):
        return tobits(p, math.nan)
    two = x * 2  # exact in binary64 for every float32 and for |x| < 2^1023
    if math.isinf(two) or two == math.floor(two):  # x is an integer or a half-integer
        if math.isinf(two) or x == math.floor(x):  # integer n
            n = int(x) if not math.isinf(two) else 0
            if which == "sin":
                return tobits(p, math.copysign(0.0, x))
            if which == "cos":
                return tobits(p, -1.0 if n % 2 else 1.0)
            if x == 0:
                return tobits(p, x)
            pos = (x > 0) == (n % 2 == 0)
            return tobits(p, 0.0 if pos else -0.0)
        n = math.floor(x)  # x = n + 1/2
        if which == "sin":
            return tobits(p, -1.0 if n % 2 else 1.0)
        if which == "cos":
            return tobits(p, 0.0)
        return tobits(p, -math.inf if n % 2 else math.inf)
    gmpy2.set_context(HI)
    r = gmpy2.fmod(mpfr(x), 2)  # exact; (-2, 2)
    t = gmpy2.const_pi() * r
    v = gmpy2.sin(t) if which == "sin" else gmpy2.cos(t) if which == "cos" else gmpy2.tan(t)
    return rnd(p, v)


def ev_pi(which):
    def ev(p, a, b, c):
        return pi_eval(which, p, a), 0, 0
    return ev


def ev_sincospi(p, a, b, c):
    return pi_eval("sin", p, a), pi_eval("cos", p, a), 0


# classification (Darwin <math.h> FP_* values) --------------------------------------------
def cls(p, a):
    x = frombits(p, a)
    if isnan(x):
        return 1
    if math.isinf(x):
        return 2
    if x == 0:
        return 3
    e, m = FMT[p]
    return 4 if (a >> m) & ((1 << e) - 1) else 5


def ev_cls(which):
    def ev(p, a, b, c):
        k = cls(p, a)
        w = 64 if p == "d" else 32
        v = {"fpclassify": k, "isfinite": int(k >= 3), "isinf": int(k == 2), "isnan": int(k == 1),
             "isnormal": int(k == 4), "signbit": a >> (w - 1)}[which]
        return v, 0, 0
    return ev


# the table --------------------------------------------------------------------------------
DEF = (-10.0, 10.0, -30, 30)
WIDE = (-1e6, 1e6, -1022, 1023)
POS = (0.0, 100.0, -1022, 1023)


def wide(p):
    return (-1e6, 1e6, -126, 127) if p == "f" else WIDE


def pos(p):
    return (0.0, 100.0, -126, 127) if p == "f" else POS


def one_arg(name, gm, d=None, f=None):
    """name (double) and name+'f' (float) through gmpy2 function gm."""
    return [(name, "d", "d", mp1(gm), [d or DEF]), (name + "f", "f", "f", mp1(gm), [f or d or DEF])]


def table():
    g = gmpy2
    T = []
    T += one_arg("acos", g.acos, (-1, 1, -60, 1))
    T += one_arg("asin", g.asin, (-1, 1, -60, 1))
    T += one_arg("atan", g.atan, (-10, 10, -60, 1023), (-10, 10, -30, 127))
    T += one_arg("acosh", g.acosh, (1, 100, 0, 1023), (1, 100, 0, 127))
    T += one_arg("asinh", g.asinh, (-100, 100, -60, 1023), (-100, 100, -30, 127))
    T += one_arg("atanh", g.atanh, (-1, 1, -60, 1))
    T += one_arg("cbrt", g.cbrt, WIDE, wide("f"))
    T += one_arg("sin", g.sin, (-10, 10, -30, 1023), (-10, 10, -30, 127))
    T += one_arg("cos", g.cos, (-10, 10, -30, 1023), (-10, 10, -30, 127))
    T += one_arg("tan", g.tan, (-10, 10, -30, 1023), (-10, 10, -30, 127))
    T += one_arg("sinh", g.sinh, (-720, 720, -30, 10), (-90, 90, -30, 7))
    T += one_arg("cosh", g.cosh, (-720, 720, -30, 10), (-90, 90, -30, 7))
    T += one_arg("tanh", g.tanh, (-20, 20, -30, 10), (-20, 20, -30, 7))
    T += one_arg("exp", g.exp, (-750, 710, -60, 10), (-105, 90, -30, 7))
    T += one_arg("exp2", g.exp2, (-1080, 1025, -60, 11), (-152, 130, -30, 8))
    T += one_arg("expm1", g.expm1, (-750, 710, -60, 10), (-105, 90, -30, 7))
    T += one_arg("log", g.log, pos("d"), pos("f"))
    T += one_arg("log2", g.log2, pos("d"), pos("f"))
    T += one_arg("log10", g.log10, pos("d"), pos("f"))
    T += one_arg("log1p", g.log1p, (-1, 10, -60, 1023), (-1, 10, -30, 127))
    T += one_arg("sqrt", g.sqrt, pos("d"), pos("f"))
    T += one_arg("erf", g.erf, (-6, 6, -60, 5), (-6, 6, -30, 5))
    T += one_arg("erfc", g.erfc, (-6, 28, -60, 6), (-6, 11, -30, 5))
    T += one_arg("tgamma", g.gamma, (-180, 172, -60, 8), (-40, 36, -30, 6))
    T += one_arg("lgamma", g.lgamma, (-100, 100, -60, 1023), (-100, 100, -30, 127))
    T = [t if t[0] not in ("lgamma", "lgammaf") else (t[0], t[1], t[2], ev_lgamma_plain, t[4]) for t in T]
    for fn in ["j0", "j1", "y0", "y1"]:
        T += one_arg(fn, getattr(g, fn), (-50, 50, -60, 20), (-50, 50, -30, 20))
    T += one_arg("ceil", g.ceil, (-1e6, 1e6, -5, 60), (-1e6, 1e6, -5, 30))
    T += one_arg("floor", g.floor, (-1e6, 1e6, -5, 60), (-1e6, 1e6, -5, 30))
    T += one_arg("trunc", g.trunc, (-1e6, 1e6, -5, 60), (-1e6, 1e6, -5, 30))
    T += one_arg("round", g.round_away, (-1e6, 1e6, -5, 60), (-1e6, 1e6, -5, 30))
    T += one_arg("rint", g.rint, (-1e6, 1e6, -5, 60), (-1e6, 1e6, -5, 30))
    T += one_arg("nearbyint", g.rint, (-1e6, 1e6, -5, 60), (-1e6, 1e6, -5, 30))
    T += [("__exp10", "d", "d", mp1(g.exp10), [(-330, 310, -60, 9)]),
          ("__exp10f", "f", "f", mp1(g.exp10), [(-46, 39, -30, 6)])]
    for s in ["", "f"]:
        p = "f" if s else "d"
        R = p
        T += [("atan2" + s, p, R, mp2(g.atan2), [DEF, DEF]),
              ("hypot" + s, p, R, mp2(g.hypot), [wide(p), wide(p)]),
              ("pow" + s, p, R, mp2(lambda x, y: x ** y), [(0, 10, -30, 30), (-50, 50, -10, 10)]),
              ("fmod" + s, p, R, mp2(g.fmod), [wide(p), (-100, 100, -30, 60 if p == "d" else 30)]),
              ("remainder" + s, p, R, mp2(g.remainder), [wide(p), (-100, 100, -30, 60 if p == "d" else 30)]),
              ("fdim" + s, p, R, ev_fdim, [DEF, DEF]),
              ("fmax" + s, p, R, minmax("max"), [DEF, DEF]),
              ("fmin" + s, p, R, minmax("min"), [DEF, DEF]),
              ("copysign" + s, p, R, ev_copysign, [DEF, DEF]),
              ("nextafter" + s, p, R, ev_nextafter, [DEF, DEF]),
              ("scalb" + s, p, R, ev_scalb, [DEF, (-1100, 1100, -3, 11)]),
              ("fma" + s, p, R, ev_fma, [DEF, DEF, DEF]),
              ("ldexp" + s, p, R + ":c", ev_ldexp, [wide(p)], (-2200, 2200), [2 ** 31 - 1, -2 ** 31]),
              ("scalbn" + s, p, R + ":c", ev_ldexp, [wide(p)], (-2200, 2200), [2 ** 31 - 1, -2 ** 31]),
              ("scalbln" + s, p, R + ":c", ev_scalbln, [wide(p)], (-2200, 2200), [2 ** 31 - 1, -2 ** 31, 2 ** 62, -2 ** 63]),
              ("jn" + s, p, R + ":c", ev_bessel("j"), [(-50, 50, -30, 10)], (-20, 20)),
              ("yn" + s, p, R + ":c", ev_bessel("y"), [(0, 50, -30, 10)], (-20, 20)),
              ("logb" + s, p, R, ev_logb, [wide(p)]),
              ("ilogb" + s, p, "i", ev_ilogb, [wide(p)]),
              ("lrint" + s, p, "l", ev_toint("rint"), [(-1e6, 1e6, -5, 70)]),
              ("llrint" + s, p, "l", ev_toint("rint"), [(-1e6, 1e6, -5, 70)]),
              ("lround" + s, p, "l", ev_toint("round"), [(-1e6, 1e6, -5, 70)]),
              ("llround" + s, p, "l", ev_toint("round"), [(-1e6, 1e6, -5, 70)]),
              ("frexp" + s, p, R + ":ptr:i", ev_frexp, [wide(p)]),
              ("modf" + s, p, R + ":ptr:" + p, ev_modf, [(-1e6, 1e6, -5, 70)]),
              ("remquo" + s, p, R + ":ptr:quo", ev_remquo, [wide(p), (-100, 100, -30, 30)]),
              ("lgamma" + s + "_r", p, R + ":ptr:i", ev_lgamma, [(-100, 100, -60, 30)]),
              ("__sinpi" + s, p, R, ev_pi("sin"), [(-4, 4, -60, 60)]),
              ("__cospi" + s, p, R, ev_pi("cos"), [(-4, 4, -60, 60)]),
              ("__tanpi" + s, p, R, ev_pi("tan"), [(-4, 4, -60, 60)]),
              ("__sincos%s_stret" % s, p, R * 2, ev_sincos, [(-10, 10, -30, 1023 if p == "d" else 127)]),
              ("__sincospi%s_stret" % s, p, R * 2, ev_sincospi, [(-4, 4, -60, 60)])]
        sfx = "d" if p == "d" else "f"
        for c in ["fpclassify", "isfinite", "isinf", "isnan", "isnormal", "signbit"]:
            T.append(("__%s%s" % (c, sfx), p, "i", ev_cls(c), [wide(p)]))
    T.append(("nexttowardf", "f", "f", ev_nexttowardf, [DEF, DEF]))
    specs = []
    for t in T:
        name, p, kind, ev, dom = t[:5]
        ints = t[5] if len(t) > 5 else None
        intedge = t[6] if len(t) > 6 else None
        parts = kind.split(":")
        k = RES[parts[0]]
        if "c" in parts:
            k |= ARG_X0_C
        if "ptr" in parts:
            k |= ARG_X0_PTR | AUX[parts[-1]]
        dm = [d if len(d) == 4 else d for d in dom]
        if name == "nexttowardf":  # second argument is a double (long double == double)
            dm = [DEF, DEF]
        specs.append({"name": name, "p": p, "kind": k, "ev": ev, "dom": dm, "ints": ints, "intedge": intedge})
    return specs


def vector(spec, n=N_DEFAULT):
    """array('Q') of 6*n words."""
    p = spec["p"]
    gmpy2.set_context(CTX[p])
    ins = inputs(spec, n)
    if spec["name"] == "nexttowardf":  # b is a double: redraw it in binary64
        rng = random.Random(b"nexttowardf-b")
        ins = [(a, d2b(b2f(b)) if rng.random() < 0.5 else sample(rng, "d", -10, 10, -30, 30), c)
               for a, b, c in ins]
    out = array.array("Q")
    ev = spec["ev"]
    for a, b, c in ins:
        gmpy2.set_context(CTX[p])
        want, aux, fl = ev(p, a, b, c)
        out.extend((a, b, c, want & M64, aux & M64, fl))
    if sys.byteorder != "little":
        out.byteswap()
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("name", nargs="?")
    ap.add_argument("--n", type=int, default=1000)
    ap.add_argument("--list", action="store_true")
    a = ap.parse_args()
    specs = {s["name"]: s for s in table()}
    if a.list or not a.name:
        for s in specs.values():
            print(s["name"], s["p"], s["kind"])
        print(len(specs), "functions")
        return 0
    v = vector(specs[a.name], a.n)
    for i in range(min(a.n, 12)):
        print(" ".join("%016x" % w for w in v[6 * i:6 * i + 6]))
    print(hashlib.sha256(v.tobytes()).hexdigest())
    return 0


if __name__ == "__main__":
    sys.exit(main())
