"""Reproduce the C03-3 load probe with the unmodified L04 build."""
import hashlib
from pathlib import Path
import runpy
import subprocess

out = Path("target/l04").resolve()
build = runpy.run_path("../libsystem_kernel/tools/run.py")["build"]
lib = Path(build(str(out), None))
g = runpy.run_path("fixtures/gen.py")
exe, _ = g["image"]("exe", g["EXE_BASE"], [("main", lambda s, pc: [g["RET"]])],
                    [], [], [], [], [], ["/usr/lib/system/libsystem_kernel.dylib"])
(out / "main").write_bytes(g["signed"](exe))
# Reproduce I02-eval #340 probe.sh, retaining the raw caller as a separate case.
obj = out / "probe.o"
raw = out / "probe.raw"
probe = out / "probe"
subprocess.run(["clang", "--target=arm64-apple-macos14", "-x", "c", "-c", "-", "-o", obj],
               input=b"int main(void) {return 0;}\n", check=True)
subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
                "-no_uuid", "-no_adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
                "-pagezero_size", "0x4000", "-o", probe, obj, "-needed_library", lib], check=True)
raw.write_bytes(probe.read_bytes())
runpy.run_path("../start/tools/round_linkedit.py")["main"](probe)
for path in (lib, out / "main", probe, raw):
    print(hashlib.sha256(path.read_bytes()).hexdigest(), path.name)
