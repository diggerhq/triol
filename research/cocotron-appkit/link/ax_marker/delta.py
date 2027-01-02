# SPDX-License-Identifier: Apache-2.0
"""Compare strict WebCore links with and without the marker slice."""

import subprocess
import sys
from pathlib import Path

out = Path(sys.argv[1]).resolve()
command = sys.argv[2:]
expected = set(Path(__file__).with_name("exports.txt").read_text().splitlines())
if command.count("-o") != 1 or not any(x.endswith(".o") for x in command):
    sys.exit("pass an expanded WebCore clang++ link command with one -o")
for arg in command:
    if "dynamic_lookup" in arg or arg == "-undefined" or "-undefined," in arg:
        sys.exit("leave the undefined-symbol policy to this checker")


def measure(label, extra):
    args = command.copy()
    args[args.index("-o") + 1] = str(out / label)
    args += ["-Wl,-undefined,error,--error-limit=0", "-fno-color-diagnostics", *extra]
    result = subprocess.run(
        args, check=False, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True
    )
    (out / (label + ".log")).write_text(result.stdout)
    prefix = "ld64.lld: error: undefined symbol: "
    names = set()
    for line in result.stdout.splitlines():
        if line.startswith(prefix):
            names.add(line[len(prefix) :])
        elif "error:" in line and not line.startswith(
            "clang++: error: linker command failed"
        ):
            sys.exit(line)
    if result.returncode != 1 or not names:
        sys.exit(f"expected an incomplete WebCore link, inspect {label}.log")
    (out / (label + ".names")).write_text("".join(n + "\n" for n in sorted(names)))
    print(label, len(names))
    return names


before = measure("before", [])
after = measure("after", [out / "libTirolAXMarkers.dylib"])
if before - after != expected or after - before:
    sys.exit(f"unexpected delta: removed {before - after}, added {after - before}")
