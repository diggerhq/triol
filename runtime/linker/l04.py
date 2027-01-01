"""Reproduce the C03-3 load probe with the unmodified L04 build."""
import hashlib
from pathlib import Path
import runpy

out = Path("target/l04").resolve()
build = runpy.run_path("../libsystem_kernel/tools/run.py")["build"]
lib = Path(build(str(out), None))
g = runpy.run_path("fixtures/gen.py")
exe, _ = g["image"]("exe", g["EXE_BASE"], [("main", lambda s, pc: [g["RET"]])],
                    [], [], [], [], [], ["/usr/lib/system/libsystem_kernel.dylib"])
(out / "main").write_bytes(g["signed"](exe))
for path in (lib, out / "main"):
    print(hashlib.sha256(path.read_bytes()).hexdigest(), path.name)
