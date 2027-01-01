"""Run in the disposable stage created by #352 check.sh --smoke."""
from pathlib import Path
import hashlib
import json
import shutil
import subprocess as sp
import sys

here = Path(__file__).resolve().parent
if Path(".git").exists() or not Path(".l056-stage").exists():
    sys.exit("Expected a disposable L05-6 smoke stage")
sys.path.insert(0, str(Path("runtime/libc-guest").resolve()))
from grade import boot

kernel = Path("integration/dynamic/kernel")

l06 = Path("runtime/libpthread")
objects = []
for src in [here/"workers.c", *sorted((l06/"src").glob("*.c"))]:
    obj = Path("images")/(src.stem + str(len(objects)) + ".o")
    sp.run(["clang", "--target=arm64-apple-macos14", "-O1", "-ffreestanding",
            "-fno-builtin", "-fno-stack-protector", "-nostdinc", "-I", l06/"include",
            "-I", l06/"src", "-c", src, "-o", obj], check=True)
    objects.append(obj)
image = Path("images/workers")
sp.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
        "-e", "_start", "-dead_strip", "-no_fixup_chains", "-no_uuid",
        "-no_adhoc_codesign", "-o", image, *objects], check=True)
symbols = sp.check_output(["llvm-nm", "-gU", image], text=True).splitlines()
entry, = [int(line.split()[0], 16) for line in symbols if line.endswith(" _start")]
image.with_suffix(".json").write_text(json.dumps(dict(v=0, entry=entry, traps={})))
print("workers", hashlib.sha256(image.read_bytes()).hexdigest(), flush=True)


def launch(image=image):
    sp.run([sys.executable, "-I", "runtime/libc-guest/launch.py", image], check=True)


vectors = json.loads((here/"vectors.json").read_text())["rows"]


def check(name):
    row = vectors[name]
    index, terminal, unsupported = row["input"], row["terminal"], row["unsupported"]
    got = boot(name, index)
    print(name, got, flush=True)
    if got != (False, b"", b"", terminal, unsupported):
        raise SystemExit(f"{name}: expected {terminal}, unsupported={unsupported}, got {got}")
    print((Path("images")/f"{name}-{index}.log").read_text().split("TIROL READY")[-1].strip())


shutil.copytree(here.parent/"kernel", kernel, dirs_exist_ok=True, ignore=shutil.ignore_patterns("target"))
launch()
check("before")

sys.path.insert(0, str(here))
from stage import stage
adapter = stage()
launch()
check("join-ulock")
check("unknown")
check("guard")
check("workq")

# Keep the TLS regions distinct. Only the second worker's initial SP is wrong.
source = adapter.read_text()
needle = "let result = self.process.dispatch("
assert source.count(needle) == 1
adapter.write_text(source.replace(needle, """
    if frame.x[16] == sys::BSDTHREAD_CREATE && frame.x[2] == BASE + 2*SIZE - PAGE {
        frame.x[2] -= SIZE;
    }
    """ + needle))
launch()
check("shared-stack")
