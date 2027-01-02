#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Compile the same Clang fixture once and link it to three L09 variants."""
import json
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
VECTOR = json.loads((HERE / "vectors.json").read_text())
PIN = VECTOR["pin"]


def build(work):
    for name in ("runtime.c", "Block.h", "Block_private.h"):
        data = subprocess.check_output(
            ["git", "show", f"{PIN}:runtime/blocks/src/{name}"], cwd=ROOT
        )
        (work / name).write_bytes(data)

    def clang(*args):
        subprocess.run(["clang", "-std=c11", "-Wall", "-Wextra", "-Werror",
                        *args], cwd=work, check=True)

    clang("-fblocks", "-I.", "-c", HERE / "suite.c", "-o", "suite.o")
    for case in ("baseline", "byref_leak", "wrong_bit"):
        options = []
        if case == "byref_leak":
            options.append("-DL09_MUTANT_BYREF_LEAK")
        if case == "wrong_bit":
            header = work / "Block_private.h"
            original = header.read_text()
            flag = "BLOCK_HAS_COPY_DISPOSE = 1 << 25,"
            if original.count(flag) != 1:
                raise SystemExit("expected one runtime helper flag definition")
            header.write_text(original.replace(flag, flag.replace("25", "26")))
        clang("-Dmalloc=count_malloc", "-Dfree=count_free", *options,
              "-c", "runtime.c", "-o", "runtime.o")
        clang("suite.o", "runtime.o", "-Wl,--wrap=_Block_object_assign",
              "-Wl,--wrap=_Block_object_dispose", "-o", case)
        run = subprocess.run([work / case], capture_output=True, text=True, timeout=10)
        status, message = VECTOR["expected"][case]
        if (run.returncode, run.stdout, run.stderr) != (status, message + "\n", ""):
            raise SystemExit(f"{case}: unexpected result {run}")
        print(f"{case} exit={status} {message}")


if __name__ == "__main__":
    print("L09", PIN, flush=True)
    with tempfile.TemporaryDirectory() as directory:
        build(Path(directory).resolve())
