# SPDX-License-Identifier: Apache-2.0
"""Exercise the Swift conversions and check a separate ARM64 client."""
import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from build import BRIDGE_SLOTS, SOURCE, output, probe, requested
from link.swift_interface import prepare


def check(work, thin, headers, string, url):
    host = work / "behavior"
    subprocess.run(["swiftc", SOURCE, HERE / "Bridges.swift", HERE / "Behavior.swift",
                    "-o", host], check=True)
    subprocess.run([host], check=True, timeout=30)
    target = "arm64-apple-macosx14.0"
    prepare(work, target)
    inc = work / "include"
    inc.mkdir()
    for path in headers.resolve().iterdir():
        if path.name not in ("dispatch", "module.modulemap"):
            (inc / path.name).symlink_to(path)
    swift = ["swiftc", "-frontend", "-target", target, "-O", "-I", work,
             "-I", HERE, "-I", HERE.parent / "locale", "-I", HERE.parent / "errors",
             "-I", string, "-I", url, "-Xcc", f"-I{inc}",
             "-disable-implicit-concurrency-module-import", "-enable-objc-interop", "-disable-availability-checking",
             "-disable-implicit-string-processing-module-import", "-parse-as-library",
             "-enable-library-evolution"]
    sources = [SOURCE, HERE.parent / "locale/Locale.swift", string / "String.swift"]
    names = requested(thin, {"Bridges.swift"}, True, False)
    imports = probe.chained(thin.read_bytes())
    bridges = {imports[i][0] for i in BRIDGE_SLOTS}
    for enabled in (False, True):
        obj = work / ("full.o" if enabled else "base.o")
        subprocess.run([*swift, "-module-name", "Foundation", *sources,
                        *([HERE / "Bridges.swift"] if enabled else []),
                        "-emit-module-path", work / "Foundation.swiftmodule",
                        "-emit-object", "-o", obj], check=True)
        defined = {r.split()[-1] for r in output("llvm-nm", "-gmU", obj)
                   if "private external" not in r}
        probe.require_equal("missing imports", names - defined, set() if enabled else bridges)
    client = work / "Consumer.o"
    subprocess.run([*swift, "-module-name", "Consumer", HERE / "Consumer.swift",
                    "-emit-object", "-o", client], check=True)
    refs = set(output("llvm-nm", "-ju", client))
    probe.require_equal("missing client imports", sorted(bridges - refs), [])
    print("PASS 14 strong and 1 weak ARM64 definitions, omission control and independent consumer")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("thin", "headers", "string", "url"):
        parser.add_argument("--" + name, required=True, type=Path)
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(tmp), **vars(parser.parse_args()))
