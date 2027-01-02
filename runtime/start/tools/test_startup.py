"""Signed C05 startup controls. Run with the build directory from tools/run.py."""
# Original, Apache-2.0. Reuse fixtures/fix.c's C05_ROUTINE guard without fix_first.
import json
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
run = runpy.run_path(str(root / "tools/run.py"))


def check(build, tmp, mode, label, slides):
    out = tmp / f"{mode}-{label}"
    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
          "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
          "-no_fixup_chains"]
    obj = build / "fix.o"
    if mode == "trap":
        obj = tmp / "trap.o"
        subprocess.run(["clang", "-target", "arm64-apple-macos14", "-ffreestanding",
                        "-DC05_ROUTINE", "-c", root / "fixtures/fix.c", "-o", obj], check=True)
    system = tmp / "libSystem.B.dylib"
    subprocess.run([x for x in ld if x != "-no_fixup_chains"] +
                   ["-fixup_chains", "-dylib", "-install_name", run["LIBSYS"],
                    "-compatibility_version", "1", "-current_version", "1",
                    "-o", system, build / "libsystem.o"], check=True)
    lib = tmp / "libc05fix.dylib"
    main = tmp / "c05prog"
    subprocess.run(ld + ["-dylib", "-install_name", run["FIX"], "-compatibility_version", "1",
                         "-current_version", "1", "-o", lib, obj, system], check=True)
    subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", main, build / "prog_s.o",
                         build / "prog.o", system, lib], check=True)
    if mode == "unsigned":
        main = build / "c05prog"
    if mode == "unsigned-lib":
        lib = build / "libc05fix.dylib"
    if mode == "tampered":
        data = bytearray(lib.read_bytes())
        data[0x1000] ^= 1
        lib.write_bytes(data)
    cmd = [sys.executable, "-I", root / "tools/startup.py", build / "kernel.elf", out,
           "--main", run["MAIN"], "--interp", f"{run['DYLD']}={build}/dyld",
           "--interp-slide", hex(slides["interp"])]
    for name, path, key in [("MAIN", main, "exe"), ("LIBSYS", system, "libsys"), ("FIX", lib, "fix")]:
        cmd += ["--image", f"{run[name]}={path}", "--slide", f"{run[name]}={slides[key]:#x}"]
    for arg in run["ARGS"]:
        cmd += ["--arg", arg]
    for env in run["ENV"]:
        cmd += ["--env", env]
    p = subprocess.run(cmd, stdout=subprocess.PIPE, text=True)
    print(label, mode, p.stdout.strip())
    r = json.loads(p.stdout)
    if mode in ("unsigned", "unsigned-lib", "tampered"):
        reason = "signature preflight denied" if mode == "tampered" else "missing signature command"
        return p.returncode == 1 and not out.exists() and reason in r["detail"]
    if mode == "trap":
        return (p.returncode == 1 and not r["main_entered"] and r["returned"] == 0
                and r["unreturned"].startswith("libc05fix.dylib:__TEXT+")
                and r["elr"].startswith("libc05fix.dylib:__TEXT+")
                and r["stop"].startswith("C05 K FAULT ec=0x3c "))
    return (p.returncode == 0 and r["returned"] == 2 and r["main_entered"]
            and r["stop"].startswith("C05 K EXIT status=37 via=libSystem "))


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        for label, slides in run["SLIDES"].items():
            for mode in ("normal", "trap", "unsigned", "unsigned-lib", "tampered"):
                if not check(Path(sys.argv[1]).resolve(), Path(directory), mode, label, slides):
                    sys.exit("unexpected startup evidence")
