"""Run in the disposable stage created by #352 check.sh --smoke."""
from pathlib import Path
import hashlib
import json
import shutil
import subprocess as sp
import sys

here = Path(__file__).resolve().parents[1]
if Path(".git").exists() or not Path(".l056-stage").exists():
    sys.exit("Expected a disposable L05-6 smoke stage")
sys.path.insert(0, str(Path("runtime/libc-guest").resolve()))
from grade import boot

kernel = Path("integration/dynamic/kernel")

l06 = Path("runtime/libpthread")
objects = []
for src in [here/"fixtures/pthread.c", *sorted((l06/"src").glob("*.c"))]:
    obj = Path("images")/(src.stem + str(len(objects)) + ".o")
    sp.run(["clang", "--target=arm64-apple-macos14", "-O1", "-ffreestanding",
            "-fno-builtin", "-fno-stack-protector", "-nostdinc", "-I", l06/"include",
            "-I", l06/"src", "-c", src, "-o", obj], check=True)
    objects.append(obj)
image = Path("images/pthread")
sp.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
        "-e", "_start", "-dead_strip", "-no_fixup_chains", "-no_uuid",
        "-no_adhoc_codesign", "-o", image, *objects], check=True)
symbols = sp.check_output(["llvm-nm", "-gU", image], text=True).splitlines()
entry, = [int(line.split()[0], 16) for line in symbols if line.endswith(" _start")]
image.with_suffix(".json").write_text(json.dumps(dict(v=0, entry=entry, traps={})))
print("pthread", hashlib.sha256(image.read_bytes()).hexdigest(), flush=True)


def launch(image=image):
    sp.run([sys.executable, "-I", "runtime/libc-guest/launch.py", image], check=True)


def check(name, index, terminal, unsupported):
    got = boot(name, index)
    print(name, got, flush=True)
    assert got == (False, b"", b"", terminal, unsupported)


# Reproduce the old four records on exactly the same L06 image.
launch()
check("baseline", 0, "T0 FAULT 1 BREAKPOINT",
      ["T0 UNSUPPORTED 1 " + name for name in ("mach_27", "bsd_372", "bsd_366", "l06_11")])
shutil.copytree(here/"kernel", kernel, dirs_exist_ok=True, ignore=shutil.ignore_patterns("target"))
launch(Path("images/thread"))
check("thread-fixed", 0, "T0 FAULT 1 BREAKPOINT", [])  # intentional brk after svc
launch()
check("pthread", 0, "T0 EXIT 1 37", [])
check("unknown", 1, "T0 EXIT 1 37", ["T0 UNSUPPORTED 1 bsd_999"])
check("terminate", 2, "T0 EXIT 1 0", [])
check("blocked", 3, "T0 FAULT 1 UNSUPPORTED", ["T0 UNSUPPORTED 1 pthread_blocked"])
check("workq", 4, "T0 EXIT 1 37", ["T0 UNSUPPORTED 1 workq_stack"])
# Drop just 366 at the C06 boundary, leaving K01 and the image untouched.
adapter = kernel/"src/guest/pthread.rs"
original = adapter.read_text()
needle = "let result = self.process.dispatch("
assert original.count(needle) == 1
try:
    adapter.write_text(original.replace(needle,
        "if frame.x[16] == 366 { return Outcome::NotMine; }\n        " + needle))
    launch()
    check("drop366", 0, "T0 FAULT 1 BREAKPOINT",
          ["T0 UNSUPPORTED 1 bsd_366", "T0 UNSUPPORTED 1 l06_11"])
finally:
    adapter.write_text(original)
