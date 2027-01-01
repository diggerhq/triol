"""Isolate the raw C06 mapping and fault path from all provider builds."""
from pathlib import Path
import json
import struct
import subprocess
import sys

from grade import boot, out

out.mkdir(exist_ok=True)
base = 1 << 32
for name, words, traps, expected in [
    # mov x0,#37; mov x16,#1; svc #0x80
    ("exit", [0xd28004a0, 0xd2800030, 0xd4001001], {}, ("T0 EXIT 1 37", [])),
    ("trap", [0xd4200000], {base+128: "_missing"},
     ("T0 FAULT 1 BREAKPOINT", ["T0 UNSUPPORTED 1 _missing"])),
    # movn x16,#26; svc #0x80; brk #0
    ("thread", [0x92800350, 0xd4001001, 0xd4200000], {},
     ("T0 FAULT 1 BREAKPOINT", ["T0 UNSUPPORTED 1 mach_27"])),
]:
    image = out/name
    b = bytearray(16384)
    struct.pack_into("<8I", b, 0, 0xfeedfacf, 0x100000c, 0, 2, 1, 72, 0, 0)
    struct.pack_into("<II16s4Q4I", b, 32, 25, 72, b"__TEXT", base, 16384, 0, 16384, 5, 5, 0, 0)
    struct.pack_into(f"<{len(words)}I", b, 128, *words)
    image.write_bytes(b)
    image.with_suffix(".json").write_text(json.dumps(dict(v=0, entry=base+128, traps=traps)))
    subprocess.run([sys.executable, "-I", "runtime/libc-guest/launch.py", image], check=True)
    got = boot(name, 0)[-2:]
    print(name, got, flush=True)
    assert got == expected
