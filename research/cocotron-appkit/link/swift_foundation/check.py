# SPDX-License-Identifier: Apache-2.0
"""Run a separate Linux client and inspect ARM64 code without staging it."""
import argparse
from pathlib import Path
import subprocess
import tempfile
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))

from build import HERE, SOURCE, imports, output, probe
from link.swift_interface import prepare


def check(thin, work):
    required = imports(thin)
    common = ["-enable-library-evolution", "-module-name", "Foundation", "-parse-as-library"]
    # Explicit path avoids picking up Linux Foundation from the driver search path.
    lib = work / "libResourceTest.so"
    subprocess.run(["swiftc", *common, "-emit-library", "-emit-module", "-emit-module-path",
                    work / "Foundation.swiftmodule", SOURCE, "-o", lib], check=True)
    client = work / "client"
    subprocess.run(["swiftc", "-I", work, lib, HERE / "Client.swift", "-o", client], check=True)
    subprocess.run([client], check=True, timeout=30)

    target = "arm64-apple-macosx14.0"
    prepare(work, target)
    swift = ["swiftc", "-frontend", "-O", "-target", target, "-I", work,
             "-disable-objc-interop", "-disable-implicit-concurrency-module-import",
             "-disable-implicit-string-processing-module-import", *common, SOURCE]
    obj, ir = work / "Localization.o", work / "Localization.ll"
    for action, dest in [("-emit-object", obj), ("-emit-ir", ir)]:
        subprocess.run([*swift, action, "-o", dest], check=True)
    public = {r.split()[-1] for r in output("llvm-nm", "-gmU", obj) if "private external" not in r}
    probe.require_equal("missing ARM64 definitions", sorted(required - public), [])
    definitions = ir.read_text().splitlines()
    for name in required:
        if not name.endswith(("tcfC", "yySSF")):
            continue
        line, = (r for r in definitions if r.startswith("define ") and f'@"{name[1:]}"(' in r)
        attr = "sret(" if name.endswith("tcfC") else "swiftself"
        probe.require_equal(name, "swiftcc void" in line and attr in line, True)
    print("PASS 10 strong ordinal-4 definitions, indirect results and mutating receivers")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--thin", type=Path, required=True)
    with tempfile.TemporaryDirectory() as work:
        check(parser.parse_args().thin, Path(work))
