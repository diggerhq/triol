# SPDX-License-Identifier: Apache-2.0
import json
from pathlib import Path
import re
import subprocess as sp
import tempfile

target = ["clang", "-target", "arm64-apple-macosx11", "-fblocks"]
ir = sp.check_output(target + ["-S", "-emit-llvm", "vectors.m", "-o", "-"], text=True)
enc = dict(re.findall(r'@enc_(\w+) = .*?c"([^"]+)\\00"', ir))
sizes = re.findall(r'@layout_(\w+) = .*?\[i32 (\d+), i32 (\d+)\]', ir)
assert len(sizes) == len(enc) == Path("vectors.m").read_text().count("\nSAMPLE(") >= 40
for label in ("narrow", "normal"):
    assert any(line.startswith("@" + label + " =") and '{?=b3}' in line
               for line in ir.splitlines())
assert re.search(r"@widths = .*\[i32 1, i32 4\]", ir)
print("LIMIT {?=b3} has sizes 1 and 4 for unsigned char and unsigned int")
with tempfile.TemporaryDirectory() as tmp:
    d = Path(tmp)
    (d / "samples.inc").write_text("".join(
        f'sample("{name}", {json.dumps(enc[name]+"24i")}, {size}, {align});\n'
        for name, size, align in sizes))
    sp.run(target + ["-ffreestanding", "-c", "encoding.c", "-o", d / "encoding.o"], check=True)
    build = ["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-I.", "-I", d,
             "test.c", "-o", d / "test"]
    sp.run(build + ["encoding.c"], check=True)
    sp.run([d / "test"], check=True, cwd=d)
    print(f"PASS {len(enc)} clang arm64 layouts and skips")
    src = Path("encoding.c").read_text()
    mutant = d / "mutant.c"
    mutant.write_text(src.replace("start = round_up(start, 8ull * t.align);", ""))
    sp.run(build + [mutant], check=True)
    r = sp.run([d / "test"], cwd=d, capture_output=True, text=True)
    assert r.returncode and "padded " in r.stderr and "expected 12/4 got 8/4" in r.stderr, r
    print("REJECT", r.stderr.splitlines()[0])
