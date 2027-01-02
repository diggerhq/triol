# SPDX-License-Identifier: Apache-2.0
"""Test environment snapshots and focus locations, then compare ARM64 definitions."""
import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.check import digest, output, probe
from link.swift_interface import prepare


def run(thin, values, work):
    probe.require_equal("Ghostty", digest(thin), probe.PIN["sha256"])
    arm = thin.read_bytes()
    dep = probe.macho.read(arm)["dylibs"][21]
    probe.require_equal("ordinal 22", (dep["name"], dep["kind"]),
                        ("/System/Library/Frameworks/SwiftUI.framework/Versions/A/SwiftUI", "load"))
    required = set((HERE/"imports.txt").read_text().splitlines())
    strong = {n for n, i, weak in probe.chained(arm) if i == 22 and not weak}
    probe.require_equal("import count", len(required), 45)
    probe.require_equal("unexpected names", sorted(required - strong), [])
    flags = ["-swift-version", "6", "-enable-library-evolution", "-module-name", "SwiftUI"]
    src = HERE/"Environment.swift"
    subprocess.run(["swiftc", "-emit-module", "-emit-library", *flags, src, values,
                    "-o", work/"libSwiftUI.so"], cwd=work, check=True)
    client = work/"client"
    subprocess.run(["swiftc", "-swift-version", "6", "-I", work, "-L", work, "-lSwiftUI",
                    HERE/"Client.swift", "-Xlinker", "-rpath", "-Xlinker", work, "-o", client], check=True)
    subprocess.run([client], check=True)
    target = "arm64-apple-macosx14.0"
    prepare(work, target)
    obj = work/"Environment.o"
    subprocess.run(["swiftc", "-frontend", "-O", "-target", target, "-I", work,
                    "-disable-objc-interop", "-disable-implicit-concurrency-module-import",
                    "-disable-implicit-string-processing-module-import", "-emit-object",
                    "-parse-as-library", *flags, "-primary-file", src, values, "-o", obj], check=True)
    public = {row.split()[-1] for row in output("llvm-nm", "-gmU", obj) if "private external" not in row}
    probe.require_equal("environment definitions", sorted(public & strong), sorted(required))
    print("PASS Swift 6 client and 45 required names in the ARM64 environment object")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--thin", type=Path, required=True)
    parser.add_argument("--values", type=Path, default=HERE.parent/"ui_values/Values.swift")
    args = parser.parse_args()
    if not args.values.is_file():
        parser.error("pass --values with the path to ui_values/Values.swift from #707")
    with tempfile.TemporaryDirectory() as tmp:
        run(args.thin, args.values.resolve(), Path(tmp))
