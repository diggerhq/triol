#!/usr/bin/env python3
"""Group imported symbol names into runtime families (original heuristic table).

This is a planning aid for C02, not evidence of which Apple sub-library
provides a symbol: the provider inside libSystem is unknown until a lawful
macOS reference observation (A09/A12). Unmatched names are reported as
"unclassified" and make the check fail so the table stays complete.
"""
import json
import sys

FAMILIES = [
    ("tlv", {"__tlv_bootstrap"}),
    ("hardening", {"___stack_chk_fail", "___stack_chk_guard", "___chkstk_darwin", "___memcpy_chk", "___assert_rtn"}),
    ("stdio", {"___stderrp", "___stdinp", "___stdoutp", "_clearerr", "_fclose", "_fdopen$DARWIN_EXTSN", "_feof",
               "_ferror", "_fflush", "_fgets", "_fileno", "_fopen$DARWIN_EXTSN", "_fprintf", "_fputc", "_fputs",
               "_fread", "_fwrite", "_getc", "_perror", "_printf", "_putchar", "_puts", "_snprintf", "_vsnprintf"}),
    ("memory", {"_malloc", "_calloc", "_realloc", "_free", "_bzero", "_memchr", "_memcmp", "_memcpy", "_memmem",
                "_memmove", "_memset", "_memset_pattern16"}),
    ("string", {"_strchr", "_strcmp", "_strcpy", "_strdup", "_strerror", "_strlen", "_strncmp", "_strrchr",
                "_strspn", "_strtol", "_atoi", "_qsort"}),
    ("ctype-locale", {"__DefaultRuneLocale", "___maskrune", "_setlocale"}),
    ("time", {"_gettimeofday", "_gmtime_r", "_localtime_r", "_mktime", "_strftime", "_strptime", "_time", "_timegm"}),
    ("process-env", {"___error", "_abort", "_atexit", "_exit", "_environ", "_getenv", "_setenv", "_unsetenv",
                     "_raise", "_arc4random", "_isatty"}),
    ("filesystem", {"_close", "_open", "_fstat", "_stat", "_pathconf", "_realpath$DARWIN_EXTSN", "_dirname"}),
    ("pthread", {"_pthread_create", "_pthread_getspecific", "_pthread_join", "_pthread_key_create",
                 "_pthread_once", "_pthread_setspecific"}),
]
LIBM = {"___exp10", "_acos", "_acosh", "_asin", "_asinh", "_atan", "_atan2", "_atanh", "_cbrt", "_cos", "_cosh",
        "_erf", "_erfc", "_exp", "_exp2", "_expm1", "_fdim", "_fmod", "_frexp", "_hypot", "_j0", "_j1", "_jn",
        "_ldexp", "_lgamma", "_lgamma_r", "_log", "_log10", "_log1p", "_log2", "_logb", "_modf", "_nextafter",
        "_nexttoward", "_pow", "_remainder", "_scalb", "_scalbln", "_sin", "_sinh", "_tan", "_tanh", "_tgamma",
        "_y0", "_y1", "_yn"}
FAMILIES.append(("libm", LIBM))


def classify(names):
    out = {f: [] for f, _ in FAMILIES}
    out["unclassified"] = []
    for n in names:
        for f, members in FAMILIES:
            if n in members:
                out[f].append(n)
                break
        else:
            out["unclassified"].append(n)
    return out


if __name__ == "__main__":
    inv = json.load(open(sys.argv[1]))
    fam = classify([i["name"] for i in inv["imports"]])
    print(json.dumps({"v": 0, "sha256": inv["sha256"], "counts": {k: len(v) for k, v in fam.items()},
                      "families": fam}, indent=1))
    sys.exit(1 if fam["unclassified"] else 0)
