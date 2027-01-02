# SPDX-License-Identifier: Apache-2.0
"""Check the Foundation error conversion subset without installing it."""
import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from build import ERROR_SLOTS, SOURCE, output, probe, requested
from link.swift_interface import prepare


def host(work):
    lib = work / "libTirolErrors.so"
    subprocess.run(["swiftc", "-parse-as-library", "-module-name", "TirolErrors", "-emit-library",
                    "-emit-module", "-emit-module-path", work / "TirolErrors.swiftmodule",
                    HERE / "Errors.swift", "-o", lib], check=True)
    subprocess.run(["swiftc", "-I", work, HERE / "main.swift", HERE / "Probe.swift", lib,
                    "-o", work / "client"], check=True)
    subprocess.run([work / "client"], check=True, timeout=30)


def diagnostic(work, thin, headers):
    names = requested(thin, set(), False, True)
    imports = probe.chained(thin.read_bytes())
    errors = {imports[i][0] for i in ERROR_SLOTS}
    target = "arm64-apple-macosx14.0"
    prepare(work, target)
    inc = work / "include"
    inc.mkdir()
    for path in headers.resolve().iterdir():
        if path.name not in ("dispatch", "module.modulemap"):
            (inc / path.name).symlink_to(path)
    swift = ["swiftc", "-frontend", "-target", target, "-O", "-I", work,
             "-I", HERE, "-I", HERE.parent / "locale", "-Xcc", f"-I{inc}",
             "-disable-implicit-concurrency-module-import", "-enable-objc-interop",
             "-disable-implicit-string-processing-module-import", "-parse-as-library",
             "-enable-library-evolution"]
    obj = work / "Foundation.o"
    subprocess.run([*swift, "-module-name", "Foundation", SOURCE, HERE / "Errors.swift",
                    "-emit-module-path", work / "Foundation.swiftmodule",
                    "-emit-object", "-o", obj], check=True)
    defined = {r.split()[-1] for r in output("llvm-nm", "-gmU", obj) if "private external" not in r}
    probe.require_equal("missing definitions", sorted(names - defined), [])
    deps = set(output("llvm-nm", "-ju", obj))
    probe.require_equal("real NSError reference", "_OBJC_CLASS_$_NSError" in deps, True)
    client = work / "Consumer.o"
    subprocess.run([*swift, "-module-name", "Consumer", HERE / "Consumer.swift",
                    "-emit-object", "-o", client], check=True)
    refs = set(output("llvm-nm", "-ju", client))
    probe.require_equal("missing client imports", sorted(errors - refs), [])
    print("PASS 12/12 strong ARM64 error definitions and independent consumer imports")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--thin", type=Path, required=True)
    parser.add_argument("--headers", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        host(Path(tmp))
        diagnostic(Path(tmp), args.thin, args.headers)
