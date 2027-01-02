# SPDX-License-Identifier: Apache-2.0
"""Relink pinned L15 objects, hiding just the reference required by the vector."""
import json
from pathlib import Path
import shlex
import subprocess
import sys

work = Path(sys.argv[1])
build = work / "build-core"
target = "Core/libswiftCore.dylib"
symbol = json.loads(Path(__file__).with_name("vector.json").read_text())["remove_export"]
# Same final Ninja rule as L15-4's relink.py, no shell evaluation.
rules = subprocess.check_output(["ninja", "-t", "commands", target], cwd=build, text=True)
rule = shlex.split(rules.splitlines()[-1])
if rule[:2] != [":", "&&"] or rule[-2:] != ["&&", ":"] or rule.count("-o") != 1:
    sys.exit("review changed L15 link rule")
cmd = rule[2:-2]
mutant = Path.cwd() / "libswiftCore.dylib"
cmd[cmd.index("-o") + 1] = str(mutant)
subprocess.run([*cmd, f"-Wl,-unexported_symbol,{symbol}"], cwd=build, check=True)


def exports(path):
    return set(subprocess.check_output(["llvm-nm", "-gjU", path], text=True).splitlines())


original = exports(work / "install-core/lib/swift/libswiftCore.dylib")
if symbol not in original or exports(mutant) != original - {symbol}:
    sys.exit(f"expected only {symbol} to disappear")
