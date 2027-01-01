#!/usr/bin/env python3
"""L05-4: writes vectors/*.tsv. Deterministic; check.sh verifies the
committed files equal a fresh run (python3 -I tools/gen_vectors.py --check).

Expected floating-point bits come from Python's float()/float.fromhex, which
round correctly to nearest-even; ctype tables come from the POSIX locale
definition (XBD 7.3.1). Row format is described in README.md.
"""
import os
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
VEC = os.path.join(HERE, "..", "vectors")

SOURCES = [
    ("c11-strtod", "ISO/IEC 9899:2011 7.22.1.3 (N1570) strtod/strtof, https://www.open-std.org/jtc1/sc22/wg14/www/docs/n1570.pdf"),
    ("c11-annexf", "ISO/IEC 9899:2011 Annex F.5 and F.10 (N1570): correctly rounded hex conversion, https://www.open-std.org/jtc1/sc22/wg14/www/docs/n1570.pdf"),
    ("c11-strtol", "ISO/IEC 9899:2011 7.22.1.4 (N1570) strtol family, https://www.open-std.org/jtc1/sc22/wg14/www/docs/n1570.pdf"),
    ("c11-qsort", "ISO/IEC 9899:2011 7.22.5.2 (N1570) qsort, https://www.open-std.org/jtc1/sc22/wg14/www/docs/n1570.pdf"),
    ("darwin-strtod", "Apple strtod(3) ERRORS (ERANGE), https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man3/strtod.3.html ; IEEE 754 roundTiesToEven for result bits"),
    ("posix-strtod", "POSIX.1-2024 strtod: ERANGE on underflow, https://pubs.opengroup.org/onlinepubs/9799919799/functions/strtod.html"),
    ("posix-memmem", "POSIX.1-2024 memmem, https://pubs.opengroup.org/onlinepubs/9799919799/functions/memmem.html"),
    ("posix-strcasecmp", "POSIX.1-2024 strcasecmp: POSIX locale compares as if lowercased, https://pubs.opengroup.org/onlinepubs/9799919799/functions/strcasecmp.html"),
    ("posix-ffs", "POSIX.1-2024 ffs, https://pubs.opengroup.org/onlinepubs/9799919799/functions/ffs.html"),
    ("posix-locale", "POSIX.1-2024 XBD 7.3.1 LC_CTYPE in the POSIX locale, https://pubs.opengroup.org/onlinepubs/9799919799/basedefs/V1_chap07.html"),
    ("darwin-strlcpy", "macOS strlcpy(3) manual, https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man3/strlcpy.3.html"),
    ("darwin-strnstr", "macOS strstr(3) manual (strnstr), https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man3/strnstr.3.html"),
    ("darwin-strsep", "macOS strsep(3) manual, https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man3/strsep.3.html"),
    ("darwin-fls", "macOS ffs(3) manual (fls), https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man3/fls.3.html"),
    ("darwin-qsort", "macOS qsort(3) manual: qsort_r thunk first, heapsort, mergesort EINVAL, https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man3/qsort_r.3.html"),
    ("darwin-ctype", "macOS isalpha(3) and related manuals list ASCII members only; high bytes unverified on a Mac, https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man3/isalpha.3.html"),
    ("bsd-strtonum", "OpenBSD strtonum(3), https://man.openbsd.org/strtonum.3 (also FreeBSD strtonum(3)); Darwin availability unverified"),
]


def esc(b):
    if isinstance(b, str):
        b = b.encode("latin-1")
    out = []
    for c in b:
        if c == 0x5C:
            out.append("\\\\")
        elif 0x20 < c < 0x7F or c == 0x20:
            out.append(chr(c))
        else:
            out.append("\\x%02x" % c)
    return "".join(out)


def d_bits(x):
    return "0x%016x" % struct.unpack("<Q", struct.pack("<d", x))[0]


def f_bits(x):
    return "0x%08x" % struct.unpack("<I", struct.pack("<f", x))[0]


def f32(text):
    """Correctly rounded binary32 from a decimal or hex string via exact
    rational rounding (Python has no direct str->float32)."""
    from fractions import Fraction
    s = text.strip()
    neg = s.startswith("-")
    s = s.lstrip("+-")
    if s.lower().startswith("0x"):
        mant, _, exp = s[2:].lower().partition("p")
        ip, _, fp = mant.partition(".")
        val = Fraction(int((ip + fp) or "0", 16), 16 ** len(fp)) * Fraction(2) ** int(exp or "0")
    else:
        val = Fraction(s)
    if val == 0:
        return -0.0 if neg else 0.0
    # binary32: 24-bit significand, min exponent -149 (subnormal quantum)
    e = val.numerator.bit_length() - val.denominator.bit_length()
    while Fraction(2) ** e > val:
        e -= 1
    while Fraction(2) ** (e + 1) <= val:
        e += 1
    q = max(e - 23, -149)
    scaled = val / Fraction(2) ** q
    n = scaled.numerator // scaled.denominator
    rem = scaled - n
    if rem > Fraction(1, 2) or (rem == Fraction(1, 2) and n % 2):
        n += 1
    r = n * Fraction(2) ** q
    if r >= Fraction(2) ** 128:
        r = float("inf")
    else:
        r = struct.unpack("<f", struct.pack("<f", float(r)))[0]
    return -r if neg else r


def conversions():
    rows = []

    def d(id_, tag, src, text, end, errno, bits=None):
        if bits is None:
            bits = d_bits(float.fromhex(text.strip()) if "0x" in text.lower() else float(text.strip()))
        rows.append((id_, tag, src, "strtod", esc(text), str(end), bits, errno))

    def f(id_, tag, src, text, end, errno, bits=None):
        rows.append((id_, tag, src, "strtof", esc(text), str(end), bits or f_bits(f32(text)), errno))

    # hex floats (exact or correctly rounded per Annex F)
    d("strtod.hex.eighth", "iso", "c11-strtod", "0x1p-3", 6, "0")
    d("strtod.hex.upper_prefix", "iso", "c11-strtod", "0X1.8P1", 7, "0")
    d("strtod.hex.fraction_only", "iso", "c11-strtod", "0x.8p0", 6, "0")
    d("strtod.hex.no_exponent", "iso", "c11-strtod", "0x1A", 4, "0")
    d("strtod.hex.dangling_p", "iso", "c11-strtod", "0x1p", 3, "0", d_bits(1.0))
    d("strtod.hex.dangling_p_sign", "iso", "c11-strtod", "0x1p+", 3, "0", d_bits(1.0))
    d("strtod.hex.bare_prefix", "iso", "c11-strtod", "0x", 1, "0", d_bits(0.0))
    d("strtod.hex.prefix_then_g", "iso", "c11-strtod", "0xg", 1, "0", d_bits(0.0))
    d("strtod.hex.dbl_max", "iso", "c11-strtod", "0x1.fffffffffffffp1023", 22, "0")
    d("strtod.hex.negative_zero", "iso", "c11-strtod", "-0x0p0", 6, "0", d_bits(-0.0))
    d("strtod.hex.tie_to_even_down", "iso", "c11-annexf", "0x1.00000000000008p0", 20, "0", d_bits(1.0))
    d("strtod.hex.tie_to_even_up", "iso", "c11-annexf", "0x1.00000000000018p0", 20, "0", "0x3ff0000000000002")
    d("strtod.hex.overflow", "darwin", "darwin-strtod", "0x1p1024", 8, "ERANGE", d_bits(float("inf")))
    # infinity and NaN spellings
    inf, ninf = d_bits(float("inf")), d_bits(float("-inf"))
    d("strtod.inf.lower", "iso", "c11-strtod", "inf", 3, "0", inf)
    d("strtod.inf.upper", "iso", "c11-strtod", "INF", 3, "0", inf)
    d("strtod.inf.infinity_upper", "iso", "c11-strtod", "INFINITY", 8, "0", inf)
    d("strtod.inf.infinity_mixed_neg", "iso", "c11-strtod", "-InFiNiTy", 9, "0", ninf)
    d("strtod.inf.plus", "iso", "c11-strtod", "+inf", 4, "0", inf)
    d("strtod.inf.partial_infinity", "iso", "c11-strtod", "infinit", 3, "0", inf)
    d("strtod.inf.prefix_in", "iso", "c11-strtod", "in", 0, "*", d_bits(0.0))
    d("strtod.nan.lower", "iso", "c11-strtod", "nan", 3, "0", "nan")
    d("strtod.nan.mixed", "iso", "c11-strtod", "NaN", 3, "0", "nan")
    d("strtod.nan.payload", "iso", "c11-strtod", "nan(abc_123)", 12, "0", "nan")
    d("strtod.nan.unclosed", "iso", "c11-strtod", "nan(", 3, "0", "nan")
    d("strtod.nan.bad_char", "iso", "c11-strtod", "nan(a b)", 3, "0", "nan")
    d("strtod.nan.negative", "iso", "c11-strtod", "-nan", 4, "0", "nan")
    # subject sequence
    d("strtod.ws.leading", "iso", "c11-strtod", " \t\n\x0b\x0c\r1.5", 9, "0", d_bits(1.5))
    d("strtod.none.dot", "iso", "c11-strtod", ".", 0, "*", d_bits(0.0))
    d("strtod.none.minus", "iso", "c11-strtod", "-", 0, "*", d_bits(0.0))
    d("strtod.none.exponent_only", "iso", "c11-strtod", "e5", 0, "*", d_bits(0.0))
    d("strtod.none.empty", "iso", "c11-strtod", "", 0, "*", d_bits(0.0))
    d("strtod.dec.exponent_then_x", "iso", "c11-strtod", "1e5x", 3, "0", d_bits(1e5))
    d("strtod.dec.dangling_e", "iso", "c11-strtod", "1e", 1, "0", d_bits(1.0))
    d("strtod.dec.dangling_e_sign", "iso", "c11-strtod", "1e+", 1, "0", d_bits(1.0))
    d("strtod.dec.tenth", "iso", "c11-annexf", "0.1", 3, "0")
    d("strtod.dec.dbl_min", "iso", "c11-strtod", "2.2250738585072014e-308", 23, "0")
    d("strtod.dec.overflow", "iso", "c11-strtod", "1e309", 5, "ERANGE", inf)
    d("strtod.dec.overflow_negative", "iso", "c11-strtod", "-1e309", 6, "ERANGE", ninf)
    # denormals: value exact; errno on an exact tiny result is left open
    d("strtod.denormal.hex_min", "iso", "c11-annexf", "0x1p-1074", 9, "*", "0x0000000000000001")
    d("strtod.denormal.hex_tie_even", "iso", "c11-annexf", "0x1.8p-1074", 11, "*", "0x0000000000000002")
    # Separate portable range probes from the Darwin boundary cases.
    d("strtod.hex.large_overflow", "iso", "c11-strtod", "0x1p2000", 8, "ERANGE", inf)
    d("strtod.erange.shortest_min", "posix", "posix-strtod", "5e-324", 6, "ERANGE", "0x0000000000000001")
    f("strtof.erange.round_to_min", "posix", "posix-strtod", "2e-45", 5, "ERANGE", "0x00000001")
    f("strtof.hex.large_overflow", "iso", "c11-strtod", "0x1p2000", 8, "ERANGE", f_bits(float("inf")))
    d("strtod.erange.denormal_nearest", "darwin", "darwin-strtod", "4.9406564584124654e-324", 23, "ERANGE", "0x0000000000000001")
    d("strtod.erange.denormal_mid", "posix", "posix-strtod", "1e-310", 6, "ERANGE")
    d("strtod.erange.above_half_min", "darwin", "darwin-strtod", "2.4703282292062328e-324", 23, "ERANGE", "0x0000000000000001")
    d("strtod.erange.below_half_min", "posix", "posix-strtod", "2.4703282292062327e-324", 23, "ERANGE", d_bits(0.0))
    d("strtod.erange.underflow_zero", "posix", "posix-strtod", "1e-400", 6, "ERANGE", d_bits(0.0))
    d("strtod.erange.underflow_negative_zero", "posix", "posix-strtod", "-1e-400", 7, "ERANGE", d_bits(-0.0))

    f("strtof.hex.denormal_min", "iso", "c11-annexf", "0x1p-149", 8, "*")
    f("strtof.hex.flt_max", "iso", "c11-strtod", "0x1.fffffep127", 14, "0")
    f("strtof.hex.tie_overflows", "darwin", "darwin-strtod", "0x1.ffffffp127", 14, "ERANGE", f_bits(float("inf")))
    f("strtof.dec.flt_max", "iso", "c11-annexf", "3.4028235e38", 12, "0")
    f("strtof.dec.overflow", "iso", "c11-strtod", "1e39", 4, "ERANGE", f_bits(float("inf")))
    f("strtof.dec.tenth", "iso", "c11-annexf", "0.1", 3, "0")
    f("strtof.inf.infinity", "iso", "c11-strtod", "Infinity", 8, "0", f_bits(float("inf")))
    f("strtof.nan.negative", "iso", "c11-strtod", "-NAN", 4, "0", "nan")
    f("strtof.erange.denormal_nearest", "darwin", "darwin-strtod", "1.4e-45", 7, "ERANGE", "0x00000001")
    f("strtof.erange.underflow_zero", "posix", "posix-strtod", "1e-46", 5, "ERANGE", f_bits(0.0))

    LLMAX, LLMIN, ULMAX = 2**63 - 1, -(2**63), 2**64 - 1

    def ll(id_, text, base, end, val, errno="0", tag="iso"):
        rows.append((id_, tag, "c11-strtol", "strtoll", esc(text), str(base), str(end), str(val), errno))

    def ull(id_, text, base, end, val, errno="0", tag="iso"):
        rows.append((id_, tag, "c11-strtol", "strtoull", esc(text), str(base), str(end), str(val), errno))

    ll("strtoll.b0.hex", "0x1f", 0, 4, 31)
    ll("strtoll.b0.hex_upper", "0X1F", 0, 4, 31)
    ll("strtoll.b0.octal", "017", 0, 3, 15)
    ll("strtoll.b0.octal_stops_at_8", "08", 0, 1, 0)
    ll("strtoll.b0.bare_prefix", "0x", 0, 1, 0)
    ll("strtoll.b0.negative_hex", "-0x10", 0, 5, -16)
    ll("strtoll.b0.ws_plus", " \t+42", 0, 5, 42)
    ll("strtoll.b0.empty", "", 0, 0, 0, "*")
    ll("strtoll.b0.only_space", "   ", 0, 0, 0, "*")
    ll("strtoll.b2.basic", "1011", 2, 4, 11)
    ll("strtoll.b2.stops_at_2", "1012", 2, 3, 5)
    ll("strtoll.b2.negative", "-101", 2, 4, -5)
    ll("strtoll.b2.no_digits", "2", 2, 0, 0, "*")
    ll("strtoll.b2.max", "1" * 63, 2, 63, LLMAX)
    ll("strtoll.b16.plain", "ff", 16, 2, 255)
    ll("strtoll.b16.prefix", "0xff", 16, 4, 255)
    ll("strtoll.b16.stops_at_z", "FfZ", 16, 2, 255)
    ll("strtoll.b16.prefix_then_g", "0xg", 16, 1, 0)
    ll("strtoll.b16.max", "7fffffffffffffff", 16, 16, LLMAX)
    ll("strtoll.b36.zz", "zz", 36, 2, 1295)
    ll("strtoll.b36.upper_z", "Z", 36, 1, 35)
    ll("strtoll.b36.max", "1y2p0ij32e8e7", 36, 13, LLMAX)
    ll("strtoll.b36.overflow", "1y2p0ij32e8e8", 36, 13, LLMAX, "ERANGE")
    ll("strtoll.b10.max", "9223372036854775807", 10, 19, LLMAX)
    ll("strtoll.b10.overflow", "9223372036854775808", 10, 19, LLMAX, "ERANGE")
    ll("strtoll.b10.min", "-9223372036854775808", 10, 20, LLMIN)
    ll("strtoll.b10.underflow", "-9223372036854775809", 10, 20, LLMIN, "ERANGE")
    ll("strtoll.b10.overflow_scans_digits", "99999999999999999999999x", 10, 23, LLMAX, "ERANGE")
    ull("strtoull.b10.max", "18446744073709551615", 10, 20, ULMAX)
    ull("strtoull.b10.overflow", "18446744073709551616", 10, 20, ULMAX, "ERANGE")
    ull("strtoull.b10.minus_one", "-1", 10, 2, ULMAX)
    ull("strtoull.b10.minus_max", "-18446744073709551615", 10, 21, 1)
    ull("strtoull.b10.minus_overflow", "-18446744073709551616", 10, 21, ULMAX, "ERANGE")
    ull("strtoull.b0.hex_max", "0xffffffffffffffff", 0, 18, ULMAX)
    ull("strtoull.b2.max", "1" * 64, 2, 64, ULMAX)
    ull("strtoull.b36.max", "3w5e11264sgsf", 36, 13, ULMAX)
    ull("strtoull.b36.overflow", "3w5e11264sgsg", 36, 13, ULMAX, "ERANGE")
    ull("strtoull.b16.bare_prefix", "0x", 16, 1, 0)

    def num(id_, text, lo, hi, val, errstr, errno):
        rows.append((id_, "darwin", "bsd-strtonum", "strtonum", esc(text), str(lo), str(hi), str(val), errstr, errno))

    # value and errstr; errno is checked in the strtonum.errno.* rows below
    num("strtonum.in_range", "42", 0, 100, 42, "-", "*")
    num("strtonum.negative_in_range", "-5", -10, 10, -5, "-", "*")
    num("strtonum.leading_space", " 7", 0, 10, 7, "-", "*")
    cases = [
        ("too_large", "101", 0, 100, "too large", "ERANGE"),
        ("too_small", "-1", 0, 100, "too small", "ERANGE"),
        ("letters", "abc", 0, 100, "invalid", "EINVAL"),
        ("trailing_junk", "12x", 0, 100, "invalid", "EINVAL"),
        ("empty", "", 0, 100, "invalid", "EINVAL"),
        ("hex_is_invalid", "0x10", 0, 100, "invalid", "EINVAL"),
        ("min_above_max", "5", 10, 1, "invalid", "EINVAL"),
        ("past_llong_max", "9223372036854775808", LLMIN, LLMAX, "too large", "ERANGE"),
        ("past_llong_min", "-9223372036854775809", LLMIN, LLMAX, "too small", "ERANGE"),
    ]
    for name, text, lo, hi, es, _ in cases:
        num("strtonum." + name, text, lo, hi, 0, es, "*")
    for name, text, lo, hi, es, e in cases:
        num("strtonum.errno." + name, text, lo, hi, 0, es, e)
    return rows


def strings():
    rows = []

    def mm(id_, hay, needle, off):
        rows.append((id_, "posix", "posix-memmem", "memmem", esc(hay), esc(needle), str(off)))

    mm("memmem.middle", b"abcabc", b"cab", 2)
    mm("memmem.empty_needle", b"abc", b"", 0)
    mm("memmem.both_empty", b"", b"", 0)
    mm("memmem.empty_haystack", b"", b"a", -1)
    mm("memmem.needle_longer", b"abc", b"abcd", -1)
    mm("memmem.embedded_nul", b"a\0b\0c", b"b\0c", 2)
    mm("memmem.overlap_restart", b"aaab", b"aab", 1)
    mm("memmem.kmp_text", b"ABC ABCDAB ABCDABCDABDE", b"ABCDABD", 15)
    mm("memmem.high_bytes", b"\xff\x80\x80", b"\x80\x80", 1)
    mm("memmem.last_byte", b"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxy", b"y", 30)

    def ns(id_, big, little, n, off):
        rows.append((id_, "darwin", "darwin-strnstr", "strnstr", esc(big), esc(little), str(n), str(off)))

    ns("strnstr.found", b"Foo Bar Baz", b"Bar", 11, 4)
    ns("strnstr.len_cuts_match", b"Foo Bar Baz", b"Bar", 6, -1)
    ns("strnstr.len_exact", b"Foo Bar Baz", b"Bar", 7, 4)
    ns("strnstr.empty_little", b"Foo", b"", 0, 0)
    ns("strnstr.stops_at_nul", b"ab\0cd", b"cd", 5, -1)
    ns("strnstr.little_longer", b"abc", b"abcd", 4, -1)
    ns("strnstr.last_char_excluded", b"abc", b"c", 2, -1)
    ns("strnstr.last_char_included", b"abc", b"c", 3, 2)

    def buf(prefix):
        assert len(prefix) <= 16
        return esc(prefix + b"#" * (16 - len(prefix)))

    def lcpy(id_, src, size, ret, prefix):
        rows.append((id_, "darwin", "darwin-strlcpy", "strlcpy", esc(src), str(size), str(ret), buf(prefix)))

    lcpy("strlcpy.fits", b"hello", 16, 5, b"hello\0")
    lcpy("strlcpy.exact_fit", b"hello", 6, 5, b"hello\0")
    lcpy("strlcpy.truncates", b"hello", 4, 5, b"hel\0")
    lcpy("strlcpy.size_one", b"hello", 1, 5, b"\0")
    lcpy("strlcpy.size_zero_untouched", b"hello", 0, 5, b"")
    lcpy("strlcpy.empty_src", b"", 8, 0, b"\0")

    def lcat(id_, init, size, src, ret, prefix):
        rows.append((id_, "darwin", "darwin-strlcpy", "strlcat", esc(init), str(size), esc(src), str(ret), buf(prefix)))

    lcat("strlcat.fits", b"ab\0", 16, b"cd", 4, b"abcd\0")
    lcat("strlcat.truncates", b"ab\0", 4, b"cdef", 6, b"abc\0")
    lcat("strlcat.no_room", b"ab\0", 3, b"cd", 4, b"ab\0")
    lcat("strlcat.dst_unterminated", b"abcd", 2, b"xyz", 5, b"abcd")
    lcat("strlcat.size_zero", b"ab\0", 0, b"cd", 2, b"ab\0")

    def sep(id_, s, delim, *toks):
        rows.append((id_, "darwin", "darwin-strsep", "strsep", esc(s), esc(delim)) + tuple(esc(t) for t in toks))

    sep("strsep.empty_fields", b"a,b,,c", b",", b"a", b"b", b"", b"c")
    sep("strsep.empty_input", b"", b",", b"")
    sep("strsep.two_delims", b"a b\tc", b" \t", b"a", b"b", b"c")
    sep("strsep.no_delims", b"abc", b"", b"abc")
    sep("strsep.edges", b",a,", b",", b"", b"a", b"")

    def cc(id_, a, b, s, tag="posix", src="posix-strcasecmp"):
        rows.append((id_, tag, src, "strcasecmp", esc(a), esc(b), str(s)))

    cc("strcasecmp.equal_mixed", b"HeLLo", b"hello", 0)
    cc("strcasecmp.less", b"a", b"B", -1)
    cc("strcasecmp.greater", b"B", b"a", 1)
    cc("strcasecmp.bracket_vs_A", b"[", b"A", -1)
    cc("strcasecmp.underscore_vs_A", b"_", b"A", -1)
    cc("strcasecmp.prefix", b"abc", b"ab", 1)
    cc("strcasecmp.empty", b"", b"", 0)
    cc("strcasecmp.high_bytes_unfolded", b"\xc9", b"\xe9", -1, "darwin", "darwin-ctype")
    for id_, a, b, n, s in (("strncasecmp.prefix_equal", b"ABCx", b"abcY", 3, 0),
                            ("strncasecmp.differs_at_n", b"ABCx", b"abcY", 4, -1),
                            ("strncasecmp.zero_length", b"a", b"b", 0, 0)):
        rows.append((id_, "posix", "posix-strcasecmp", "strncasecmp", esc(a), esc(b), str(n), str(s)))

    for x, r in ((0, 0), (1, 1), (12, 3), (0x80000000, 32), (0xFFFFFFFF, 1)):
        rows.append(("ffs.0x%x" % x, "posix", "posix-ffs", "ffs", "0x%x" % x, str(r)))
    for x, r in ((0, 0), (1, 1), (12, 4), (0x7FFFFFFF, 31), (0x80000000, 32)):
        rows.append(("fls.0x%x" % x, "darwin", "darwin-fls", "fls", "0x%x" % x, str(r)))
    return rows


CLASSES = {
    "upper": set(range(0x41, 0x5B)),
    "lower": set(range(0x61, 0x7B)),
    "digit": set(range(0x30, 0x3A)),
    "space": {0x20, 0x09, 0x0A, 0x0B, 0x0C, 0x0D},
    "blank": {0x20, 0x09},
    "cntrl": set(range(0x00, 0x20)) | {0x7F},
    "punct": set(range(0x21, 0x30)) | set(range(0x3A, 0x41)) | set(range(0x5B, 0x61)) | set(range(0x7B, 0x7F)),
    "xdigit": set(range(0x30, 0x3A)) | set(range(0x41, 0x47)) | set(range(0x61, 0x67)),
}
CLASSES["alpha"] = CLASSES["upper"] | CLASSES["lower"]
CLASSES["alnum"] = CLASSES["alpha"] | CLASSES["digit"]
CLASSES["graph"] = CLASSES["alnum"] | CLASSES["punct"]
CLASSES["print"] = CLASSES["graph"] | {0x20}
ORDER = ["alnum", "alpha", "blank", "cntrl", "digit", "graph", "lower", "print", "punct", "space", "upper", "xdigit"]


def ctype():
    rows = []
    for name in ORDER:
        members = CLASSES[name]
        bits = "".join("%x" % sum(8 >> j for j in range(4) if (4 * i + j) in members) for i in range(64))
        rows.append(("ctype.%s.ascii_eof" % name, "posix", "posix-locale", "ctype", name, "0-127", bits, "0"))
        rows.append(("ctype.%s.high" % name, "darwin", "darwin-ctype", "ctype", name, "128-255", bits, "-"))
    up = "".join("%02x" % (c - 32 if 0x61 <= c <= 0x7A else c) for c in range(256))
    lo = "".join("%02x" % (c + 32 if 0x41 <= c <= 0x5A else c) for c in range(256))
    rows.append(("toupper.ascii_eof", "posix", "posix-locale", "toupper", "0-127", up, "EOF"))
    rows.append(("toupper.high", "darwin", "darwin-ctype", "toupper", "128-255", up, "-"))
    rows.append(("tolower.ascii_eof", "posix", "posix-locale", "tolower", "0-127", lo, "EOF"))
    rows.append(("tolower.high", "darwin", "darwin-ctype", "tolower", "128-255", lo, "-"))
    return rows


def sorting():
    rows = []
    ints = lambda xs: ",".join(str(x) for x in xs)
    data = [5, 3, 9, 1, 3, -7, 0, 2147483647, -2147483648, 42]
    rows.append(("qsort.mixed", "iso", "c11-qsort", "qsort", ints(data), ints(sorted(data))))
    rows.append(("qsort.empty", "iso", "c11-qsort", "qsort", "", ""))
    rows.append(("qsort.single", "iso", "c11-qsort", "qsort", "2", "2"))
    rows.append(("qsort_r.thunk_first_asc", "darwin", "darwin-qsort", "qsort_r", ints(data), "asc", ints(sorted(data))))
    rows.append(("qsort_r.thunk_first_desc", "darwin", "darwin-qsort", "qsort_r", ints(data), "desc", ints(sorted(data, reverse=True))))
    for op in ("heapsort", "mergesort"):
        rows.append(("%s.sorts" % op, "darwin", "darwin-qsort", op, ints(data), "4", "0", "*", ints(sorted(data))))
        rows.append(("%s.empty" % op, "darwin", "darwin-qsort", op, "", "4", "0", "*", ""))
        rows.append(("%s.width_zero_einval" % op, "darwin", "darwin-qsort", op, "5,3", "0", "-1", "EINVAL", "5,3"))
    rows.append(("mergesort.width_below_half_pointer_einval", "darwin", "darwin-qsort", "mergesort", "5,3", "2", "-1", "EINVAL", "5,3"))
    # stability: keys repeat, values record input order
    keys = [(i * 7) % 5 for i in range(40)]
    pairs = [(k, i) for i, k in enumerate(keys)]
    fmt = lambda ps: ",".join("%d:%d" % p for p in ps)
    rows.append(("mergesort.stable", "darwin", "darwin-qsort", "mergesort_stable", fmt(pairs), fmt(sorted(pairs, key=lambda p: p[0]))))
    return rows


def render(rows, title):
    out = ["# L05-4 %s. Generated by tools/gen_vectors.py; do not edit." % title,
           "# id\ttag\tsource\top\targs... (see README.md)"]
    seen = set()
    for r in rows:
        if r is None:
            continue
        assert r[0] not in seen, r[0]
        seen.add(r[0])
        assert all("\t" not in x and "\n" not in x for x in r), r
        out.append("\t".join(r))
    return "\n".join(out) + "\n"


def files():
    src = "# L05-4 sources. Generated by tools/gen_vectors.py.\n# key\tcitation\n" + \
        "".join("%s\t%s\n" % s for s in SOURCES)
    return {
        "sources.tsv": src,
        "conversions.tsv": render(conversions(), "strtod, strtof, strtoll, strtoull, strtonum"),
        "strings.tsv": render(strings(), "string.h and strings.h"),
        "ctype.tsv": render(ctype(), "ctype in the C locale for 0..255 and EOF"),
        "sort.tsv": render(sorting(), "qsort, qsort_r, heapsort, mergesort"),
    }


def main():
    check = "--check" in sys.argv[1:]
    keys = {k for k, _ in SOURCES}
    bad = 0
    for name, text in files().items():
        if name != "sources.tsv":
            for line in text.splitlines():
                if line and not line.startswith("#") and line.split("\t")[2] not in keys:
                    print("unknown source in %s: %s" % (name, line), file=sys.stderr)
                    bad = 1
        path = os.path.join(VEC, name)
        if check:
            try:
                cur = open(path, encoding="utf-8").read()
            except FileNotFoundError:
                cur = None
            if cur != text:
                print("stale: vectors/%s (run tools/gen_vectors.py)" % name, file=sys.stderr)
                bad = 1
        else:
            os.makedirs(VEC, exist_ok=True)
            with open(path, "w", encoding="utf-8") as fh:
                fh.write(text)
    return bad


if __name__ == "__main__":
    sys.exit(main())
