#!/usr/bin/env python3
"""Print an EL0 image's layout for the guest kernel: base, text_len, data_off, data_len
(file bytes), mem_len (with bss), entry. Reads ELF64 program headers."""
import struct, sys

d = open(sys.argv[1], "rb").read()
assert d[:4] == b"\x7fELF" and d[4] == 2
entry, phoff = struct.unpack_from("<QQ", d, 24)
phentsize, phnum = struct.unpack_from("<HH", d, 54)
loads = []
for i in range(phnum):
    typ, flags, off, va, pa, filesz, memsz, align = struct.unpack_from("<IIQQQQQQ", d, phoff + i * phentsize)
    if typ == 1 and memsz:
        loads.append((va, filesz, memsz, flags))
text, data = loads[0], loads[1]
assert text[3] == 5 and data[3] == 6, loads
base = text[0]
print(f"base={base:#x} text_len={text[2]:#x} data_off={data[0]-base:#x} data_len={data[1]:#x} "
      f"mem_len={data[0]+data[2]-base:#x} entry={entry:#x}")
