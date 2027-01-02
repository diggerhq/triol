# SPDX-License-Identifier: Apache-2.0
"""Replay an archived strict combined link from its original cwd."""

import hashlib
import json
import subprocess
import sys
from pathlib import Path

report, providers, out = (Path(x).resolve() for x in sys.argv[1:])
out.mkdir()
args = json.loads((report / "combined.argv.json").read_text())
control = set((report / "combined.names").read_text().splitlines())
cwd = Path((report / "cwd.txt").read_text().strip())
if (
    hashlib.sha256((report / "combined.names").read_bytes()).hexdigest()
    != "e75a02bf5cbdfa0385ecc92a250010007ed1d66c8ab3723eebdb53b93abaaa11"
    or args.count("-o") != 1
    or "-Wl,-demangle,-undefined,error,--error-limit=0" not in args
    or any("dynamic_lookup" in x for x in args)
):
    sys.exit("expected the strict 21-name control")

extra = {"identity": "IOSurfaceGetID", "encoding": "TECGetWebTextEncodings"}
for label, units in [
    ("control", []),
    ("identity", ["identity"]),
    ("encoding", ["encoding"]),
    ("both", list(extra)),
]:
    cmd = args + [str(providers / (unit + ".dylib")) for unit in units]
    cmd[cmd.index("-o") + 1] = str(out / label)
    (out / (label + ".argv.json")).write_text(json.dumps(cmd, indent=1) + "\n")
    result = subprocess.run(
        cmd,
        check=False,
        cwd=cwd,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    (out / (label + ".log")).write_text(result.stdout)
    names = set()
    prefix = "ld64.lld: error: undefined symbol: "
    for line in result.stdout.splitlines():
        if line.startswith(prefix):
            names.add(line[len(prefix) :])
        elif "error:" in line and not line.startswith(
            "clang++: error: linker command failed"
        ):
            sys.exit(line)
    (out / (label + ".names")).write_text("".join(n + "\n" for n in sorted(names)))
    print(label, result.returncode, len(names), sorted(control - names), flush=True)
    expected = {extra[k] for k in units}
    if result.returncode != 1 or control - names != expected or names - control:
        sys.exit(f"unexpected delta, additions {names - control}")
