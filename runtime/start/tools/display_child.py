"""Run after tools/run.py, passing the same output directory."""
import os
from pathlib import Path
import runpy
import subprocess
import sys

root = Path(__file__).resolve().parents[1]
run = runpy.run_path(str(root / "tools/run.py"))
base = Path(sys.argv[1]).resolve()
out = base / "display-child"
out.mkdir(exist_ok=True)
files = {n: str(base / "build" / n) for n in ("libSystem.B.dylib", "dyld")}
files["tstart"] = str(root / "target/debug/tstart")
build = ["sh", root / "harness/build.sh", out]
for flags in (dict(C05_DISPLAY="1", C05_SINGLE_CHILD="1"),
              dict(C05_UNIX="1", C05_SINGLE_CHILD="1"),
              dict(C05_DISPLAY_CHILD="1", C05_SERIAL_STDIN="1"),
              dict(C05_DISPLAY_CHILD="1", C05_EXT2="1"),
              dict(C05_DISPLAY_CHILD="1", C05_DISPLAY_INPUT="1"),
              dict(C05_DISPLAY_CHILD="1", C05_WORKER="1"),
              dict(C05_DISPLAY_CHILD="1", C05_CPU_FRAMES="1")):
    if subprocess.run(build, env=dict(os.environ, **flags)).returncode == 0:
        raise RuntimeError(flags)
subprocess.run(build, env=dict(os.environ, C05_DISPLAY_CHILD="1"), check=True)
objects = []
for source in ("display_child", "display", "xrgb"):
    obj = out / (source + ".o")
    flags = ["-Dmain=draw"] if source == "display" else []
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
                    "-fno-stack-protector", *flags, "-c", root/"fixtures"/(source+".c"),
                    "-o", obj], check=True)
    objects.append(obj)
probe = out / "probe"
subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
                "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
                "-no_fixup_chains", "-pagezero_size", "0x4000", "-o", probe, *objects,
                files["libSystem.B.dylib"]], check=True)
for label, slides in run["SLIDES"].items():
    dest = out / label
    images = [(run["MAIN"], str(probe)), (run["LIBSYS"], files["libSystem.B.dylib"])]
    rc, result, err = run["tstart"](str(dest), files, slides, images=images,
                                    extra=["--aliases", "--verify-signatures"])
    if rc:
        raise RuntimeError((result, err))
    serial = run["qemu"](str(dest), str(out/"kernel.elf"), 10)
    seen = [line for line in serial.splitlines() if line.startswith("C05 DISPLAY")]
    # Same 320x200 surface as the independent model in display.py.
    if (seen != ["C05 DISPLAY mapped=1 hash=2e73200f2f3f5c25"] or
            "C05 K EXIT status=37 via=libSystem" not in serial or "el1_traps=0 done" not in serial):
        raise RuntimeError((label, serial[-1000:]))
    print("PASS signed display child", label, seen[0])
