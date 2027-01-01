#!/usr/bin/env python3
"""Rerun L15 #270's final Core link on existing objects, without changing the build."""
import argparse
from pathlib import Path
import shlex
import subprocess
import tempfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("swift", type=Path, help="pinned runtime/swift directory with work/build-core")
parser.add_argument("--drop-error", action="store_true", help="also omit ___error from C04")
parser.add_argument("--minimal", action="store_true", help="link only L15's Stubs.cpp.o")
args = parser.parse_args()
swift = args.swift.resolve()
build = swift / "work/build-core"
target = "Core/libswiftCore.dylib"
commands = subprocess.check_output(["ninja", "-t", "commands", target], cwd=build, text=True)
line = shlex.split(commands.splitlines()[-1])
if line[:2] != [":", "&&"] or line[-2:] != ["&&", ":"]:
    parser.error("unexpected Ninja link rule")
cmd = line[2:-2]
if args.minimal:
    obj = "stubs/CMakeFiles/swiftStdlibStubs.dir/Stubs.cpp.o"
    if obj not in cmd:
        parser.error("missing Stubs.cpp.o in link rule")
    cmd = [arg for arg in cmd if not arg.endswith(".o") or arg == obj]
here = Path(__file__).resolve().parent
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    cmd[cmd.index("-o") + 1] = str(root / "libswiftCore.dylib")
    # An empty sysroot prevents fallback to a handwritten stub.
    cmd[cmd.index("-isysroot") + 1] = tmp
    for directory in (swift / "tests/stubs/tbd", here):
        if args.drop_error and directory == here:
            for path in here.glob("*.tbd"):
                text = path.read_text()
                if path.resolve().name == "libSystem.B.tbd":
                    text = text.replace("___error, ", "")
                (root / path.name).write_text(text)
            directory = root
        label = "Stubs.cpp.o" if args.minimal else "Core"
        print(f"Linking {label} against {directory}", flush=True)
        result = subprocess.run([*cmd, "-L" + str(directory), "-Wl,--error-limit=0"], cwd=build)
        if result.returncode:
            raise SystemExit(result.returncode)
