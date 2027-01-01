"""Grade default SIGABRT in the shared guest, independently of the provider."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from diag import LIBSYSTEM, diag, images, run

target = "aarch64-unknown-none-softfloat"
fixtures = Path(os.environ["TIROL_C06_FIXTURES"])
work = Path("build/abort").resolve()
work.mkdir(parents=True, exist_ok=True)
reference = json.loads(Path("../../fixtures/native/expected/fail-abort-signal.json").read_text())["outcome"]
if reference != dict(exit=None, signal=6, stdout_hex="", stderr_hex="", timed_out=False, file_effects=[]):
    sys.exit("unexpected C01 signal reference")


def boot(case):
    obj = work / "caller.o"
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-O1", "-ffreestanding",
                    "-fstack-protector-all", "-D" + case, "-c", "fixtures/abort.c", "-o", obj], check=True)
    imports = subprocess.check_output(["llvm-nm", "-uj", obj], text=True).splitlines()
    if case == "SIGNAL" and "_abort" not in imports:
        sys.exit("missing abort import")
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
                    "-no_uuid", "-no_adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
                    "-fixup_chains", "-pagezero_size", "0x4000", "-o", work / "c06prog", obj,
                    work / "libSystem.B.dylib", work / "libc06.dylib"], check=True)
    subprocess.run([sys.executable, "-I", "../../runtime/start/tools/round_linkedit.py",
                    work / "c06prog"], check=True)
    return launch(case)


def launch(case):
    # Keep libc06 present on launch 3 to prove a healthy task can follow both deaths.
    subprocess.run(["cargo", "build", "--offline", "--locked", "--manifest-path", "kernel/Cargo.toml",
                    "--target", target, "--target-dir", work / "kernel", "--features", "diag,neg-with-dylib"],
                   check=True, env=dict(os.environ, TIROL_C06_FIXTURES=str(work)))
    return run(work / "kernel" / target / "debug/tirol-dynamic", work / (case + ".log"))[1]


def transcript(lines, terminal):
    expected = ["T0 BOOT 14"]
    for n in (1, 2, 3):
        expected.extend([f"T0 START {n}", terminal.format(n=n) if n < 3 else "T0 EXIT 3 37"])
        ends = diag(lines, "END", n)
        if len(ends) != 1 or ends[0]["pid"] != str(n) or int(ends[0]["released"]) <= 0 or any(
                ends[0][key] != "0" for key in ("left", "frames", "tables")):
            sys.exit(f"bad teardown for launch {n}: {ends}")
    expected.extend(["T0 START 4", "T0 FAULT 4 FIXUP_BOUNDS", "T0 CLEAN 0 0", "T0 END"])
    if len({images(lines, n)[0][LIBSYSTEM] for n in (1, 2)}) != 2:
        sys.exit("duplicate libSystem slides")
    return [line for line in lines if line.startswith("T0 ")] == expected


for name in ("libSystem.B.dylib", "libc06.dylib", "libc06-noinit.dylib", "libc06-badfixup.dylib", "dyld"):
    shutil.copyfile(fixtures / name, work / name)
signal = "T0 SIGNAL {n} " + str(reference["signal"])
symbols = subprocess.check_output(["llvm-nm", "-g", work / "libSystem.B.dylib"], text=True)
offset = next(int(line.split()[0], 16) for line in symbols.splitlines() if line.endswith(" T _abort"))
for case, terminal in (("REJECT", "T0 EXIT {n} 96"), ("EXIT134", "T0 EXIT {n} 134"), ("RETURN", "T0 EXIT {n} 96"),
                       ("TRAP", "T0 FAULT {n} BREAKPOINT"), ("SIGNAL", signal)):
    lines = boot(case)
    if not transcript(lines, terminal) or transcript(lines, signal) != (case == "SIGNAL"):
        sys.exit(f"{case}: unexpected abort result {[l for l in lines if l.startswith('T0 ')]}")
    if case == "SIGNAL":
        for n in (1, 2):
            events = diag(lines, "SIGNAL", n)
            # Return PC after the ninth instruction, the kill SVC.
            site = images(lines, n)[0][LIBSYSTEM] + offset + 36
            if len(events) != 1 or events[0]["pid"] != str(n) or events[0]["signal"] != "6" or int(events[0]["site"], 16) != site:
                sys.exit(f"wrong termination source {events}")
    elif diag(lines, "SIGNAL"):
        sys.exit(f"{case} incorrectly signalled")
    print(f"PASS {case} both slides, clean teardown and healthy successor")

# Reuse the positive executable. Remove only the new object from the provider.
objects = work / "objects"
subprocess.run(["sh", "../../runtime/libsystem/build-protected.sh", objects], check=True)
library = work / "libSystem.B.dylib"
subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
                "-no_uuid", "-no_adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
                "-dylib", "-compatibility_version", "1.0.0", "-current_version", "1.0.0",
                "-install_name", LIBSYSTEM, "-o", library,
                *(objects / name for name in ("libsystem.o", "protector.o", "stdio.o", "udivti3.o", "file.o", "strings.o"))], check=True)
subprocess.run([sys.executable, "-I", "../../runtime/start/tools/round_linkedit.py", library], check=True)
lines = launch("missing")
for n in (1, 2):
    refused = [l for l in lines if l.startswith(f"TIROL DIAG REFUSED launch={n} ")]
    if (len(refused) != 1 or "_abort in " + LIBSYSTEM not in refused[0]
            or f"T0 FAULT {n} UNRESOLVED_SYMBOL" not in lines):
        sys.exit(f"wrong refusal at launch {n}")
if diag(lines, "LAUNCH") or diag(lines, "SVC") or lines[-2:] != ["T0 CLEAN 0 0", "T0 END"]:
    sys.exit("missing export allowed execution or leaked resources")
print("PASS missing _abort rejected before entry at both slides")
