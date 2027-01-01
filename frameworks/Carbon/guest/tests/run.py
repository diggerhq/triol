"""Boot the actual provider with a synthetic client and test-only CF dependency."""
from pathlib import Path
import runpy
import subprocess
import sys

here = Path(__file__).resolve().parent
start = here.parents[3] / "runtime/start"
c05 = runpy.run_path(str(start / "tools/run.py"))
out = Path(sys.argv[1]).resolve()
carbon = "/System/Library/Frameworks/Carbon.framework/Versions/A/Carbon"
cf = "/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation"
files = {"tstart": str(start / "target/debug/tstart"), "dyld": str(out / "dyld")}
cc = ["clang", "--target=arm64-apple-macos14", "-O2", "-fno-stack-protector", "-ffreestanding", "-c"]
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info", "-fixup_chains"]

def build(*args):
    subprocess.run(args, check=True, cwd=out)

build(*cc, here / "app.c", "-o", "app.o")
for mode, status in [("normal", 37), ("failure", 41)]:
    flags = ["-DFAIL_DATA"] if mode == "failure" else []
    build(*cc, *flags, here / "cf.c", "-o", "cf.o")
    build(*ld, "-dylib", "-install_name", cf, "-o", "CoreFoundation", "cf.o")
    build(*ld, "-pagezero_size", "0x4000", "-o", "app", "app.o", "libSystem.B.dylib",
          "Carbon", "CoreFoundation")
    images = [(name, str(out / file)) for name, file in [
        (c05["MAIN"], "app"), (c05["LIBSYS"], "libSystem.B.dylib"),
        (carbon, "Carbon"), (cf, "CoreFoundation")]]
    for label, slides in c05["SLIDES"].items():
        dest = str(out / (mode + label))
        extra = ["--aliases", "--verify-signatures", "--slide", f"{carbon}={slides['fix']:#x}",
                 "--slide", f"{cf}={slides['fix']+0x1000000:#x}"]
        rc, result, err = c05["tstart"](dest, files, slides, extra=extra, images=images)
        if rc:
            sys.exit((result, err))
        serial = c05["qemu"](dest, str(out / "kernel.elf"), 10)
        if f"C05 K EXIT status={status} via=libSystem" not in serial or "T0 UNSUPPORTED" in serial:
            sys.exit(serial[-800:])
        print(f"PASS Carbon {label} {mode} status={status}")
