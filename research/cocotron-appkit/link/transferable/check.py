# SPDX-License-Identifier: Apache-2.0
"""Check generic protocol dispatch on Linux and count ARM64 definitions."""
import argparse
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.check import output, probe
from link.swift_interface import prepare

NAME = "CoreTransferable"
LIB = f"/System/Library/Frameworks/{NAME}.framework/Versions/A/{NAME}"
FLAGS = ["-enable-library-evolution", "-module-name", NAME, HERE / "Protocols.swift"]


def host(work):
    subprocess.run(["swiftc", "-emit-module", "-emit-library", *FLAGS], cwd=work, check=True)
    client = HERE / "Client.swift"
    subprocess.run(["swiftc", "-I", work, "-L", work, "-lCoreTransferable", client,
                    "-Xlinker", "-rpath", "-Xlinker", work, "-o", work / "client"], check=True)
    subprocess.run([work / "client"], check=True)
    bad = subprocess.run(["swiftc", "-typecheck", "-DWRONG_ITEM", "-I", work, client],
                         capture_output=True, text=True)
    if not bad.returncode or not all(s in bad.stderr for s in ("Unrelated", "Message", "buildBlock")):
        raise ValueError(f"expected builder item mismatch, got {bad.stderr}")
    print("PASS generic representation, body dispatch and wrong-item rejection")


def cross(work, arm):
    probe.require_equal("slice", hashlib.sha256(arm).hexdigest(), probe.PIN["sha256"])
    dep = probe.macho.read(arm)["dylibs"][15]
    probe.require_equal("ordinal 16", (dep["name"], dep["kind"]), (LIB, "load"))
    required = {s for s, i, weak in probe.chained(arm) if i == 16 and not weak}
    probe.require_equal("strong imports", len(required), 10)
    target = "arm64-apple-macosx14.0"
    prepare(work, target)
    obj = work / "Protocols.o"
    subprocess.run(["swiftc", "-frontend", "-target", target, "-I", work, "-O",
                    "-disable-objc-interop", "-disable-implicit-concurrency-module-import",
                    "-disable-implicit-string-processing-module-import", "-emit-object",
                    "-parse-as-library", *FLAGS, "-o", obj], check=True)
    public = {line.split()[-1] for line in output("llvm-nm", "-gmU", obj)
              if "private external" not in line}
    names = (HERE / "imports.txt").read_text().splitlines()
    probe.require_equal("protocol names", sorted(public & required), names)
    probe.require_equal("protocol count", len(names), 5)
    print("PASS 5/10 ARM64 definitions, object only")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--thin", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        arm = args.thin.read_bytes() if args.thin else probe.pinned_main(work, False)[1]
        host(work)
        cross(work, arm)
