# SPDX-License-Identifier: Apache-2.0
"""Host-only WebCore link check with the old and new strict providers."""

import subprocess
import sys
from pathlib import Path

out = Path(sys.argv[1]).resolve()
args = sys.argv[2:]
expected = set(Path(__file__).with_name("extra.txt").read_text().splitlines())
if args.count("-o") != 1:
    sys.exit("expected a single -o")
if any("dynamic_lookup" in x or x == "-undefined" or "-undefined," in x for x in args):
    sys.exit("leave undefined policy to this checker")


def measure(label):
    cmd = args.copy()
    cmd[cmd.index("-o") + 1] = out / ("WebCore." + label)
    idx = cmd.index("CoreUI") - 1
    if cmd[idx] != "-framework":
        sys.exit("expected -framework CoreUI")
    cmd[idx : idx + 2] = [out / ("CoreUI." + label)]
    cmd += ["-Wl,-undefined,error,--error-limit=0", "-fno-color-diagnostics"]
    result = subprocess.run(
        cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, check=False
    )
    (out / (label + ".log")).write_text(result.stdout)
    names = set()
    for line in result.stdout.splitlines():
        if line.startswith("ld64.lld: error: undefined symbol: "):
            names.add(line.split("undefined symbol: ")[1])
        elif "error:" in line and not line.startswith(
            "clang++: error: linker command failed"
        ):
            sys.exit(line)
    if result.returncode != 1 or not names:
        sys.exit("expected an incomplete WebCore link")
    (out / (label + ".names")).write_text("".join(n + "\n" for n in sorted(names)))
    print(label, len(names))
    return names


a = measure("baseline")
b = measure("expanded")
if a - b != expected or b - a:
    sys.exit(f"removed {a - b}, added {b - a}")
