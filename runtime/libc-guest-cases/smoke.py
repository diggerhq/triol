"""Independent raw EL0 checks of the C01 input path, without libc startup."""
import json
import os
from pathlib import Path
import struct
import subprocess
import sys

sys.path.insert(0, "runtime/libc-guest")
from grade import boot, out

cases = json.loads(Path("fixtures/native/cases.json").read_text())["cases"]
out.mkdir(exist_ok=True)
image = out/"raw"


def run(case, omit=False):
    i = cases.index(case)
    fixture = case["fixtures"]
    # One RX Mach-O segment using the L05-6 smoke layout. At +128:
    # adr x0,path (+256); mov x1,0; open; b.cs exit. Otherwise read stdin.
    svc = 0xd4001001
    words = ([0x10000400, 0xd2800001, 0xd28000b0, svc, 0x54000002 | (12 << 5)]
             if fixture else [0xd2800000])
    # sub sp,sp,1024; mov x1,sp; mov x2,1024; read; mov x2,x0;
    # mov x0,1; write; mov x0,0; exit (or open errno).
    words += [0xd11003ff, 0x910003e1, 0xd2808002, 0xd2800070, svc,
              0xaa0003e2, 0x910003e1, 0xd2800020, 0xd2800090, svc, 0xd2800000,
              0xd2800030, svc]
    base = 1 << 32
    data = bytearray(16384)
    struct.pack_into("<8I", data, 0, 0xfeedfacf, 0x100000c, 0, 2, 1, 72, 0, 0)
    struct.pack_into("<II16s4Q4I", data, 32, 25, 72, b"__TEXT", base, len(data),
                     0, len(data), 5, 5, 0, 0)
    struct.pack_into(f"<{len(words)}I", data, 128, *words)
    if fixture:
        data[256:264] = b"data.bin"
    image.write_bytes(data)
    image.with_suffix(".json").write_text(json.dumps(dict(v=0, entry=base+128, traps={})))
    subprocess.run([sys.executable, "-I", "launch_case.py", image],
                   env=dict(os.environ, OMIT_FILE="1" if omit else ""), check=True)
    got = boot("raw-missing" if omit else "raw", i)
    expected = bytes.fromhex(fixture[0]["hex"] if fixture else case["stdin_hex"])
    assert got == (False, b"" if omit else expected, b"", "T0 EXIT 1 "+("2" if omit else "0"), []), got
    print("raw", case["id"], len(got[1]), got[3], flush=True)


for case in cases:
    if case["stdin_hex"] or case["fixtures"]:
        run(case)
    if case["fixtures"]:
        run(case, omit=True)
