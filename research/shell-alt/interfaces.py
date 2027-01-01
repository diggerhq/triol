"""Build and verify the unmodified C04 and L04 export sets from this checkout."""
from pathlib import Path
import runpy
import subprocess

runtime = Path(__file__).resolve().parents[2] / "runtime"
system = runtime / "libsystem"
kernel = runtime / "libsystem_kernel"
runpy.run_path(str(system / "tools/run.py"))["link_lib"](
    str(system / "src/libsystem.S"), "libSystem.B.dylib", "system.o")
runpy.run_path(str(kernel / "tools/run.py"))["build"]("kernel", None)
for image, tbd in [("libSystem.B.dylib", "system.tbd"),
                   ("kernel/libsystem_kernel.dylib", "kernel.tbd")]:
    subprocess.run(["llvm-readtapi", "--stubify", "--filetype=tbd-v4",
                    image, "-o", tbd], check=True)
    subprocess.run(["llvm-readtapi", "--compare", tbd, image], check=True)
