# SPDX-License-Identifier: Apache-2.0
"""Run the C05 ownership RPC from a signed, freestanding arm64 caller."""
import os
from pathlib import Path
import runpy
import subprocess as sp
import sys

here = Path(__file__).resolve().parent
start = here.parents[1]
driver = runpy.run_path(str(start / "tools/run.py"))
if len(sys.argv) not in (2, 3) or (len(sys.argv) == 3 and sys.argv[2] != "--l04"):
    sys.exit("check.py NEW_OUTPUT_DIRECTORY [--l04]")
out = Path(sys.argv[1]).resolve()
out.mkdir()
for unit in ("fixtures", "guest", "harness"):
    sp.run(["sh", start / unit / "build.sh", out], check=True,
           env=dict(os.environ, C05_ENTRY_OWNER="1"))
stock = out / "stock"
stock.mkdir()
sp.run(["sh", start / "harness/build.sh", stock], check=True,
       env=dict(os.environ, C05_ENTRY_OWNER="0"))
sp.run(["cargo", "build", "--locked", "--bin", "tstart"], cwd=start, check=True)


def run(*args):
    sp.run(args, cwd=out, check=True)


cc = ["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
      "-fno-stack-protector", "-c"]
objects = ["client.o"]
if len(sys.argv) == 3:
    ref = "fe3f3748a11626ccb31a5bbc39399d17de40b3fc"
    archive = sp.check_output(["git", "archive", ref, "runtime/libsystem_kernel",
                               "spec/arm64/facts.json"], cwd=start.parents[1])
    sp.run(["tar", "-xf", "-"], input=archive, cwd=out, check=True)
    l04 = out / "runtime/libsystem_kernel"
    src = l04 / "src"
    run(sys.executable, "-I", l04 / "tools/gen.py", out / "gen")
    for path in (out / "gen/mig.c", out / "gen/mach.S", src / "mach_msg.c", src / "errno.S"):
        run(*cc, "-I", src, path)
        objects.append(path.stem + ".o")
    cc.append("-DL04")
run(*cc, "-Wall", "-Wextra", "-Werror", here / "client.c")
ld = ("ld64.lld -arch arm64 -platform_version macos 14 14 -Z -undefined error "
      "-adhoc_codesign -no_uuid -no_function_starts -no_data_in_code_info").split()
system = "libSystem.B.dylib"
lib = "libc05fix.dylib"
for name, key, inputs in [(system, "LIBSYS", ["-fixup_chains", "libsystem.o"]),
                          (lib, "FIX", ["-no_fixup_chains", "fix.o", system])]:
    run(*ld, "-dylib", "-install_name", driver[key], "-compatibility_version", "1",
        "-current_version", "1", *inputs, "-o", name)
link = [*ld, "-pagezero_size", "0x4000", "-fixup_chains", "-dead_strip", *objects, system, "-o", "client"]
run(*link)
if len(sys.argv) == 3:
    symbols = sp.check_output(["llvm-nm", "--defined-only", "client"], cwd=out, text=True)
    for symbol in ("task_create_identity_token", "mach_memory_entry_ownership",
                   "mig_get_reply_port", "mach_msg_trap"):
        if f" T _{symbol}\n" not in symbols:
            raise RuntimeError(f"missing generated binding {symbol}")
files = {name: str(out / name) for name in [system, lib, "dyld"]}
files.update(c05prog=str(out / "client"), tstart=str(start / "target/debug/tstart"))
for label, slides in driver["SLIDES"].items():
    dest = str(out / label)
    rc, result, err = driver["tstart"](
        dest, files, slides, extra=["--aliases", "--verify-signatures"]
    )
    if rc:
        raise RuntimeError((result, err))
    disabled = driver["qemu"](dest, str(stock / "kernel.elf"), 15)
    (stock / (label + ".log")).write_text(disabled)
    if "C05 K EXIT status=46 via=libSystem" not in disabled or "entry passed" in disabled:
        raise RuntimeError(disabled)
    serial = driver["qemu"](dest, str(out / "kernel.elf"), 15)
    (out / (label + ".log")).write_text(serial)
    if serial.count("entry passed") != 1 or "C05 K EXIT status=37 via=libSystem" not in serial:
        raise RuntimeError(serial)
    print(label, "PASS stock rejection, 4902 and cleanup, exit 37")

# Repeat with two preexisting task references and a deliberate extra copy.
for label, flags, status in (("startup", [], 37), ("leak", ["-DLEAK_COPY"], 91)):
    run(*cc, "-DEXTRA_REFS", *flags, here / "client.c", "-o", label + ".o")
    run(*(label + ".o" if a == "client.o" else label if a == "client" else a for a in link))
    files.update(c05prog=str(out / label))
    dest = str(out / (label + "-s1"))
    rc, result, err = driver["tstart"](
        dest, files, driver["SLIDES"]["s1"], extra=["--aliases", "--verify-signatures"]
    )
    if rc:
        raise RuntimeError((result, err))
    serial = driver["qemu"](dest, str(out / "kernel.elf"), 15)
    (out / (label + ".log")).write_text(serial)
    if f"C05 K EXIT status={status} via=libSystem" not in serial:
        raise RuntimeError(serial)
    print(label, "PASS expected exit", status)
