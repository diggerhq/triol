#!/usr/bin/env python3
"""Generate the trap stubs for src/unsupported.list.

Usage: gen_unsupported.py LIST OUT.S       assembly: each symbol is `movz x16,#id; brk #0x4c09`
       gen_unsupported.py LIST --rust OUT  Rust table (id -> report name) for the guest kernel
"""
import re, sys

rows = []
for line in open(sys.argv[1]):
    line = line.split("#", 1)[0].split()
    if not line:
        continue
    ident, sym, what = int(line[0]), line[1], line[2]
    assert 0 < ident < 65536 and re.fullmatch(r"[0-9a-z_]{1,32}", what), line
    rows.append((ident, sym, what))
assert len({r[0] for r in rows}) == len(rows) and len({r[1] for r in rows}) == len(rows)

if sys.argv[2] == "--rust":
    with open(sys.argv[3], "w") as f:
        f.write("// Generated from src/unsupported.list by tools/gen_unsupported.py.\n")
        f.write("pub const UNSUPPORTED: &[(u64, &str)] = &[\n")
        for i, _, w in rows:
            f.write(f'    ({i}, "{w}"),\n')
        f.write("];\n")
    sys.exit(0)

macho = "--macho" in sys.argv
out = [a for a in sys.argv[2:] if not a.startswith("--")][0]
with open(out, "w") as f:
    f.write("// Generated from src/unsupported.list by tools/gen_unsupported.py.\n")
    f.write("// Declared-but-unimplemented entry points: report and trap, never return.\n")
    f.write(".text\n")
    for i, sym, _ in rows:
        s = ("_" if macho else "") + sym
        f.write(f".globl {s}\n.p2align 2\n{s}:\n    movz x16, #{i}\n    brk #0x4c09\n    b {s}\n")
