#!/bin/bash
set -euo pipefail
cd "$1/runtime"
out="$(dirname "$PWD")/build"
mkdir -p "$out"
python3 -IB - "$out" <<'PY'
from pathlib import Path
import runpy
import sys

out = Path(sys.argv[1])
runpy.run_path("libsystem/tools/run.py")["link_lib"](
    "libsystem/src/libsystem.S", str(out/"libSystem.B.dylib"), str(out/"system.o"))
runpy.run_path("libsystem_kernel/tools/run.py")["build"](str(out/"kernel"), None)
runpy.run_path("libm/tools/build.py")["build"](str(out/"math"))
runpy.run_path("libpthread/tools/run.py")["build"](str(out/"l06"), None)
PY
python3 -IB llvm-rt/tools/build.py --out "$out/l08" --cache "${L08_CACHE:-$out/cache}" -j 4
python3 -IB objc/tools/build.py --out "$out/r01"
