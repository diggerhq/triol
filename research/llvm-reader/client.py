"""Generate bitcode locally, run a native control, emit the Darwin client."""
from pathlib import Path
import os
import subprocess as sp
import sys

here = Path(__file__).resolve().parent
out = Path(sys.argv[1]).resolve()
def output(*cmd):
    return sp.check_output(cmd, text=True).strip()

if output("llvm-config", "--version") != "21.1.8" or "21.1.8" not in output("llvm-as", "--version"):
    raise SystemExit("require LLVM 21.1.8")
with (out/"fixture.h").open("w") as h:
    for name, n in [("valid", 42), ("other", 43)]:
        ir = f'define i32 @answer() {{ ret i32 {n} }}\n'
        data = sp.check_output(["llvm-as", "-o", "-", "-"], input=ir.encode())
        print(f'static const unsigned char {name}[] = {{', file=h)
        for pos in range(0, len(data), 16):
            print(",".join(map(str, data[pos:pos+16])) + ",", file=h)
        print("};", file=h)
flags = ["-Wall", "-Wextra", "-Werror", "-I", out, here/"probe.c"]
lib = output("llvm-config", "--libdir")
sp.run(["clang", *flags, "-I", output("llvm-config", "--includedir"),
        f"-L{lib}", f"-Wl,-rpath,{lib}", "-lLLVM", "-o", out/"native"], check=True)
status = sp.run([out/"native"]).returncode
if status != 37:
    raise SystemExit(f"native control failed {status}")
print("PASS native 21.1.8, 42 vs 43, truncated, invalid magic, repeat")
src = Path(os.getenv("SRC", out/"src"))
cc = os.getenv("CC", "clang")
res = os.getenv("RESOURCE_DIR") or output(cc, "-print-resource-dir")
sp.run([cc, "--target=arm64-apple-macos14", "-isysroot", out/"sysroot",
        f"-resource-dir={res}", "-Oz", "-ffreestanding", "-fno-stack-protector",
        "-I", out/"build/include", "-I", src/"llvm/include", *flags,
        "-c", "-o", out/"probe.o"], check=True)
names = sorted(output("llvm-nm", "-ju", out/"probe.o").splitlines())
if not names or not all(s.startswith("_LLVM") for s in names):
    raise SystemExit(f"unexpected dependencies {names}")
(out/"exports.txt").write_text("".join(s+"\n" for s in names))
print("ARM64 client imports", len(names))
