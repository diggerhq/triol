#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
import argparse
import ctypes as c
import hashlib
import json
import locale
import mmap
from pathlib import Path
import subprocess
import tempfile

from model import INITIAL, number, strings, vectors

HERE = Path(__file__).resolve().parent
SOURCE = HERE.parents[2] / "runtime/c-strings/strings.c"
ASM = r'__asm__ volatile("svc #0x1051\n brk #0x4c05" ::: "x16", "memory");'
MANIFEST = json.loads((HERE / "vectors.json").read_text())
BASES = MANIFEST["bases"]
SEED = MANIFEST["seed"]


def replace_once(source, old, new):
    if source.count(old) != 1:
        raise RuntimeError(f"review changed provider before replacing {old!r}")
    return source.replace(old, new)


def build(directory, source, name):
    (directory / "subject.c").write_text(source)
    path = directory / (name + ".so")
    subprocess.run(["clang", "-std=c11", "-O2", "-fno-builtin", "-shared", "-fPIC",
                    "-Wall", "-Werror", "-I", directory, HERE / "host.c", "-o", path],
                   check=True)
    lib = c.CDLL(str(path))
    lib.subject_len.argtypes = [c.c_void_p]
    lib.subject_len.restype = c.c_size_t
    lib.subject_cmp.argtypes = [c.c_void_p, c.c_void_p]
    lib.convert.argtypes = [c.c_void_p, c.c_int, c.c_int, c.c_int, c.POINTER(c.c_uint64)]
    return lib


def guarded(data):
    # Keep the mapping alive until all calls on its pointer return.
    page = mmap.PAGESIZE
    mem = mmap.mmap(-1, 2 * page)
    start = c.addressof(c.c_char.from_buffer(mem))
    protect = c.CDLL(None, use_errno=True).mprotect
    protect.argtypes = [c.c_void_p, c.c_size_t, c.c_int]
    if protect(start + page, page, 0):
        raise OSError(c.get_errno(), "mprotect")
    offset = page - len(data) - 1
    mem[offset:page] = data + b"\0"
    return mem, start + offset


def observe(lib, ptr, base, unsigned):
    out = (c.c_uint64 * 3)()
    if not lib.convert(ptr, base, unsigned, INITIAL, out):
        return None
    value, end, error = out
    if not unsigned:
        value = c.c_int64(value).value
    return value, end, error


def compare(lib, case, a, b):
    result = lib.subject_cmp(a, b)
    actual = (result > 0) - (result < 0), lib.subject_len(a)
    if actual != strings(*case):
        raise ValueError(f"strings expected {strings(*case)} got {actual}")
    for base in BASES:
        for unsigned in (False, True):
            want = number(case[0], base, unsigned)
            got = observe(lib, a, base, unsigned)
            if got is not None and got != want:
                raise ValueError(f"base={base} unsigned={unsigned} expected {want} got {got}")
            yield base, unsigned, got


def check_oracle(cases):
    # Secondary sanity check only. Never use host results as expected values.
    locale.setlocale(locale.LC_ALL, "C")
    libc = c.CDLL(None, use_errno=True)
    for unsigned, fn in enumerate((libc.strtol, libc.strtoul)):
        fn.argtypes = [c.c_void_p, c.POINTER(c.c_void_p), c.c_int]
        fn.restype = c.c_ulong if unsigned else c.c_long
        for name, (data, _) in cases.items():
            buf = c.create_string_buffer(data)
            for base in BASES:
                end = c.c_void_p()
                c.set_errno(INITIAL)
                value = fn(buf, c.byref(end), base)
                got = value, end.value - c.addressof(buf), c.get_errno()
                want = number(data, base, unsigned)
                if got != want:
                    raise SystemExit(f"model vs Linux {name} {fn.__name__} base={base} "
                                     f"expected {want} got {got}")
    print(f"Linux libc sanity check matched={2 * len(BASES) * len(cases)}")


def run(lib, cases):
    missing = {(base, u): 0 for base in BASES for u in (False, True)}
    for name, case in cases.items():
        a, b = case
        if name == "boundary":
            left, a = guarded(a)
            right, b = guarded(b)
        try:
            for base, u, got in compare(lib, case, a, b):
                if got is None:
                    if name == "prefix-30":
                        print(f"{name} input='0' base={base} unsigned={u} "
                              f"expected={number(case[0], base, u)} got=unsupported")
                    missing[base, u] += 1
        except ValueError as err:
            raise SystemExit(f"FAIL {name} {case!r} {err}") from err
    for (base, u), count in missing.items():
        fn = "strtoul" if u else "strtol"
        if count and (base == 10 or count != len(cases)):
            raise SystemExit(f"FAIL unexpected traps {fn} base={base} count={count}")
        print(f"{fn} base={base} matched={len(cases)-count} unsupported={count}")
    return any(missing.values())


def controls(directory, source, cases):
    mutants = [
        ("signed", "high-byte", "return *p - *q;",
         "return (signed char)*p - (signed char)*q;", "strings"),
        ("offset", "end-offset", "s : p);", "s : p + 1);", "base=10"),
    ]
    for name, vector, old, new, reason in mutants:
        lib = build(directory, replace_once(source, old, new), name)
        case = cases[vector]
        try:
            list(compare(lib, case, *case))
        except ValueError as err:
            if not str(err).startswith(reason):
                raise
            print(f"REJECT {name} on {vector}: {err}")
        else:
            raise SystemExit(f"FAIL surviving mutant {name}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--decimal-only", action="store_true",
                        help="allow wholly unsupported nondecimal bases")
    args = parser.parse_args()
    cases = {name: (a, b) for name, a, b in vectors(SEED)}
    rows = [[name, a.hex(), b.hex()] for name, (a, b) in cases.items()]
    digest = hashlib.sha256(json.dumps([0, SEED, BASES, rows], separators=(",", ":")).encode()).hexdigest()
    print(f"seed={SEED} vectors={len(rows)} sha256={digest}")
    if digest != MANIFEST["sha256"]:
        raise SystemExit("corpus drift")
    for data, base, unsigned, expected in MANIFEST["examples"]:
        if number(data.encode(), base, unsigned) != tuple(expected):
            raise SystemExit(f"model mismatch on {data!r} base={base}")
    check_oracle(cases)
    source = SOURCE.read_bytes()
    print("strings.c sha256=" + hashlib.sha256(source).hexdigest())
    source = replace_once(source.decode(), ASM, "longjmp(trap, 1);")
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)
        blocked = run(build(directory, source, "main"), cases)
        print(f"strcmp and strlen matched={len(rows)} each")
        controls(directory, source, cases)
    if blocked:
        print("HOLD L05-1 nondecimal conversions unsupported")
        if not args.decimal_only:
            raise SystemExit(1)


if __name__ == "__main__":
    main()
