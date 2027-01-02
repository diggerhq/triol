"""Run against the wired disposable L05 stage."""
from pathlib import Path
import hashlib
import json
import subprocess as sp
import sys

sys.path.insert(0, "runtime/libc-guest")
from grade import boot, out

out.mkdir(exist_ok=True)
image = out / "mmap"
sp.run(["clang", "--target=arm64-apple-macos14", "-c", Path(__file__).with_suffix(".S"),
        "-o", out/"mmap.o"], check=True)
sp.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
        "-e", "_start", "-no_fixup_chains", "-no_uuid", "-no_adhoc_codesign",
        "-o", image, out/"mmap.o"], check=True)
symbols = sp.check_output(["llvm-nm", "-gU", image], text=True).splitlines()
entry, = [int(line.split()[0], 16) for line in symbols if line.endswith(" _start")]
image.with_suffix(".json").write_text(json.dumps(dict(v=0, entry=entry, traps={})))
print("mmap", hashlib.sha256(image.read_bytes()).hexdigest(), flush=True)
launcher = Path("launch_case.py")


def launch(script):
    sp.run([sys.executable, "-I", script, image], check=True)


launch(launcher)
for i, (data, terminal, unsupported) in enumerate([
    (b"A", "EXIT 1 37", []),
    (b"A", "FAULT 1 PROTECTION", []),
    (b"", "EXIT 1 45", ["T0 UNSUPPORTED 1 vm_map_file_00000002"]),
    (b"", "EXIT 1 22", []),
]):
    got = boot("mmap", i)
    print(i, got, flush=True)
    assert got == (False, data, b"", "T0 "+terminal, unsupported)

mutant = Path("leak.py")
code = launcher.read_text()
assert code.count('"--locked"') == 1
mutant.write_text(code.replace('"--locked"', '"--locked", "--features", "neg-mmap-leak"'))
launch(mutant)
try:
    boot("leak", 0)
except AssertionError:
    lines = (out/"leak-0.log").read_text().splitlines()
    assert lines[-4:] == ["T0 PANIC mmap_pages_1", "T0 EXIT 1 37", "T0 CLEAN 0 0", "T0 END"], lines
    print("leak rejected", lines[-4:])
else:
    raise AssertionError("missed skipped teardown")
