"""Exercise a compiler-protected caller in the shared C06 kernel, without test hooks."""
from pathlib import Path
import os
import shutil
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from diag import LIBSYSTEM, diag, images, run

target = "aarch64-unknown-none-softfloat"
fixtures = Path(os.environ["TIROL_C06_FIXTURES"])
work = Path("build/protected").resolve()
work.mkdir(parents=True, exist_ok=True)
for name in ("libSystem.B.dylib", "libc06.dylib", "libc06-noinit.dylib",
             "libc06-badfixup.dylib", "dyld"):
    shutil.copyfile(fixtures / name, work / name)


def command(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


cc = ["clang", "--target=arm64-apple-macos14"]
command(*cc, "-c", "../../runtime/stack-protector/tests/damage.S", "-o", work / "damage.o")
symbols = subprocess.check_output(["llvm-nm", "-g", work / "libSystem.B.dylib"], text=True)
failure = next(int(line.split()[0], 16) for line in symbols.splitlines()
               if line.endswith(" T ___stack_chk_fail"))
for corrupt in (False, True):
    case = "corrupt" if corrupt else "normal"
    command(*cc, "-O1", "-ffreestanding", "-fstack-protector-all", "-fno-omit-frame-pointer",
            *(["-DCORRUPT"] if corrupt else []), "-c", "fixtures/protected.c", "-o", work / "caller.o")
    imports = subprocess.check_output(["llvm-nm", "-uj", work / "caller.o"], text=True)
    if not {"___stack_chk_guard", "___stack_chk_fail", "___udivti3"} <= set(imports.splitlines()):
        sys.exit(f"{case}: missing compiler stack protection or division helper")
    command("ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
            "-no_uuid", "-no_adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
            "-fixup_chains", "-pagezero_size", "0x4000", "-o", work / "c06prog",
            work / "caller.o", work / "damage.o", work / "libSystem.B.dylib", work / "libc06.dylib")
    command(sys.executable, "-I", "../../runtime/start/tools/round_linkedit.py", work / "c06prog")
    command("cargo", "build", "--offline", "--locked", "--manifest-path", "kernel/Cargo.toml",
            "--target", target, "--target-dir", work / "kernel", "--features", "diag",
            env=dict(os.environ, TIROL_C06_FIXTURES=str(work)))
    _, lines = run(work / "kernel" / target / "debug/tirol-dynamic", work / (case + ".log"))
    bases = set()
    expected = ["T0 BOOT 14"]
    for n in (1, 2):
        base = images(lines, n)[0][LIBSYSTEM]
        bases.add(base)
        expected.append(f"T0 START {n}")
        for fd, marker in ((1, b"READY"), (2, b"ERR"), (1, b"DAMAGED" if corrupt else b"POST")):
            expected.append(f"T0 DATA {n} {fd} {marker.hex()}")
        expected.append(f"T0 EXIT {n} {127 if corrupt else 37}")
        # ELR points immediately after the third instruction (exit SVC).
        svc = diag(lines, "SVC", n)[-1]
        if svc["x16"] != "1" or (corrupt and int(svc["site"], 16) != base + failure + 12):
            sys.exit(f"{case} launch {n}: unexpected exit site")
    expected += ["T0 START 3", "T0 FAULT 3 MISSING_DYLIB", "T0 START 4",
                 "T0 FAULT 4 FIXUP_BOUNDS", "T0 CLEAN 0 0", "T0 END"]
    actual = [line for line in lines if line.startswith("T0 ")]
    if len(bases) != 2 or actual != expected:
        sys.exit(f"{case}: unexpected slides or transcript {actual}")
    print(f"PASS protected {case} at both libSystem slides")
