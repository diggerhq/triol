# SPDX-License-Identifier: Apache-2.0
"""Run the SDK dylib with a signed caller under the Unix C05 harness."""
import os
from pathlib import Path
import runpy
import subprocess as sp
import sys

here = Path(__file__).resolve().parent
start = here.parents[3] / "runtime/start"
driver = runpy.run_path(str(start / "tools/run.py"))
if len(sys.argv) != 4:
    sys.exit("check.py OWNERSHIP_SDK FILES_SDK NEW_OUTPUT")
base = Path(sys.argv[1]).resolve() / "libsystem_kernel.dylib"
sdk = Path(sys.argv[2]).resolve() / "libsystem_kernel.dylib"
out = Path(sys.argv[3]).resolve()
out.mkdir()


def run(*args, cwd=out):
    sp.run(args, cwd=cwd, check=True, env=dict(os.environ, C05_UNIX="1"))


for unit in ("fixtures", "guest", "harness"):
    run("sh", start / unit / "build.sh", out, cwd=start)
run("cargo", "build", "--locked", "--manifest-path", start / "Cargo.toml", "--bin", "tstart", cwd=start)
run("clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
    "-fno-stack-protector", "-Wall", "-Wextra", "-Werror", "-c", here / "client.c")
ld = ("ld64.lld -arch arm64 -platform_version macos 14 14 -Z -undefined error "
      "-adhoc_codesign -no_uuid -no_function_starts -no_data_in_code_info -fixup_chains").split()
system = out / "libSystem.B.dylib"
run(*ld, "-dylib", "-install_name", driver["LIBSYS"], "-compatibility_version", "1",
    "-current_version", "1", "libsystem.o", "-o", system)
link = [*ld, "-pagezero_size", "0x4000", "client.o"]
control = sp.run([*link, base, system, "-o", "control"], cwd=out, capture_output=True, text=True)
missing = {line.split()[-1] for line in control.stderr.splitlines() if "undefined symbol:" in line}
if not control.returncode or missing != {"_renameat", "_renameatx_np", "_futimens",
                                        "_posix_spawn_file_actions_addfchdir_np"}:
    raise RuntimeError(control.stderr)
run(*link, sdk, system, "-o", "client")
files = dict(dyld=str(out / "dyld"), tstart=str(start / "target/debug/tstart"))
path = "/usr/lib/system/libsystem_kernel.dylib"
images = [(driver["MAIN"], str(out / "client")), (driver["LIBSYS"], str(system)), (path, str(sdk))]
for label, slides in driver["SLIDES"].items():
    dest = str(out / label)
    rc, result, err = driver["tstart"](
        dest, files, slides, images=images,
        extra=["--aliases", "--verify-signatures", "--slide", f"{path}={slides['fix']:#x}"]
    )
    if rc:
        raise RuntimeError((result, err))
    serial = driver["qemu"](dest, str(out / "kernel.elf"), 15)
    (out / (label + ".log")).write_text(serial)
    if "C05 K EXIT status=37 via=libSystem" not in serial:
        raise RuntimeError(serial[-1200:])
    print(label, "PASS file operations and spawn actions, exit 37")
