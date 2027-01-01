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

for case, defines, fault in [
    ("valid stack", [], None),
    ("guard crossing", ["-DCROSS"], 0x807000),
    ("no-op misses guard", ["-DCROSS", "-DNOOP"], None),
    ("partial final read", ["-DPARTIAL"], 0x807FD0),
    ("skipped tail misses guard", ["-DPARTIAL", "-DSKIP_TAIL"], None),
]:
    subprocess.run(["clang", "--target=aarch64-none-elf", "-c", *defines,
                    f"-DPROBE_OFFSET={offset}", "tests/stack.S", "-o", "build/stack.o"], check=True)
    subprocess.run(["ld.lld", "-z", "max-page-size=4096", "-T", "tests/stack.ld",
                    "build/stack.o", "-o", "build/stack"], check=True)
    result = subprocess.run(["qemu-aarch64", "-strace", "build/stack"],
                            timeout=5, capture_output=True, text=True)
    expected = 0 if fault is None else -signal.SIGSEGV
    if result.returncode != expected:
        raise SystemExit(f"{case}: got {result.returncode}, want {expected}: {result.stderr!r}")
    # Check the guest siginfo record, independent of the host QEMU crash report.
    addresses = re.findall(r"--- SIGSEGV \{[^}]*si_addr=(0x[0-9a-fA-F]+)", result.stderr)
    if [int(a, 16) for a in addresses] != ([] if fault is None else [fault]):
        raise SystemExit(f"{case}: unexpected fault address: {result.stderr!r}")
    print(f"PASS {case}", *addresses)
