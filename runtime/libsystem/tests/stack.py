"""Run the actual position-independent arm64 probe instructions under QEMU user mode."""
import re
import resource
import signal
import subprocess

resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
lib = "build/libSystem.B.dylib"
nm = subprocess.check_output(["llvm-nm", "-g", lib], text=True)
sections = subprocess.check_output(["llvm-objdump", "--section-headers", lib], text=True)
addr = int(re.search(r"^([0-9a-fA-F]+) T ___chkstk_darwin$", nm, re.M)[1], 16)
text = re.search(r"\s__text\s+(\w+)\s+(\w+)\s+TEXT", sections)
offset = addr - int(text[2], 16)
if not 0 <= offset < int(text[1], 16):
    raise SystemExit("probe outside text")
subprocess.run(["llvm-objcopy", "--dump-section", "__TEXT,__text=build/probe-text.bin",
                lib, "build/inspected.dylib"], check=True)

for case, defines, expected in [
    ("valid stack", [], 0),
    ("guard crossing", ["-DCROSS"], -signal.SIGSEGV),
    ("no-op misses guard", ["-DCROSS", "-DNOOP"], 0),
]:
    subprocess.run(["clang", "--target=aarch64-none-elf", "-c", *defines,
                    f"-DPROBE_OFFSET={offset}", "tests/stack.S", "-o", "build/stack.o"], check=True)
    subprocess.run(["ld.lld", "-z", "max-page-size=4096", "-T", "tests/stack.ld",
                    "build/stack.o", "-o", "build/stack"], check=True)
    result = subprocess.run(["qemu-aarch64", "build/stack"], timeout=5, capture_output=True)
    if result.returncode != expected:
        raise SystemExit(f"{case}: got {result.returncode}, want {expected}: {result.stderr!r}")
    print(f"PASS {case}")
