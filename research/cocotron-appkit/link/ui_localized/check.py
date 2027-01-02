# SPDX-License-Identifier: Apache-2.0
"""Test localized integer interpolation, then compare ARM64 definitions."""
import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.check import digest, output, probe
from link.swift_interface import prepare


def run(thin, work):
    probe.require_equal("Ghostty", digest(thin), probe.PIN["sha256"])
    arm = thin.read_bytes()
    dep = probe.macho.read(arm)["dylibs"][21]
    probe.require_equal("ordinal 22", (dep["name"], dep["kind"]),
                        ("/System/Library/Frameworks/SwiftUI.framework/Versions/A/SwiftUI", "load"))
    required = set((HERE/"imports.txt").read_text().splitlines())
    strong = {n for n, i, weak in probe.chained(arm) if i == 22 and not weak}
    probe.require_equal("import count", len(required), 9)
    family = {n for n in strong if n.startswith(("_$s7SwiftUI18LocalizedStringKeyV",
                                               "_$sSi7SwiftUI18_FormatSpecifiable",
                                               "_$sSu7SwiftUI18_FormatSpecifiable"))}
    probe.require_equal("measured names", sorted(family), sorted(required))
    flags = ["-swift-version", "6", "-enable-library-evolution", "-module-name", "SwiftUI"]
    src = HERE/"Key.swift"
    subprocess.run(["swiftc", "-emit-module", "-emit-library", *flags, src,
                    "-o", work/"libSwiftUI.so"], cwd=work, check=True)
    client = work/"client"
    subprocess.run(["swiftc", "-swift-version", "6", "-I", work, "-L", work, "-lSwiftUI",
                    HERE/"Client.swift", "-Xlinker", "-rpath", "-Xlinker", work, "-o", client], check=True)
    subprocess.run([client], check=True)
    target = "arm64-apple-macosx14.0"
    prepare(work, target)
    obj = work/"Key.o"
    frontend = ["swiftc", "-frontend", "-O", "-target", target, "-I", work,
                    "-disable-objc-interop", "-disable-implicit-concurrency-module-import",
                    "-disable-implicit-string-processing-module-import", "-parse-as-library", *flags, src]
    subprocess.run([*frontend, "-emit-object", "-o", obj], check=True)
    ir = work/"Key.ll"
    subprocess.run([*frontend, "-emit-ir", "-o", ir], check=True)
    constructors = [n for n in required if "13stringLiteral" in n or "19stringInterpolation" in n]
    probe.require_equal("key constructors", len(constructors), 2)
    definitions = [line for line in ir.read_text().splitlines() if line.startswith("define ")]
    for symbol in constructors:
        prefix, = (line.split("@", 1)[0] for line in definitions if f'@"{symbol[1:]}"(' in line)
        probe.require_equal(symbol, prefix.strip().endswith("swiftcc { i64, ptr, i1, ptr }"), True)
    public = {row.split()[-1] for row in output("llvm-nm", "-gmU", obj) if "private external" not in row}
    probe.require_equal("localization definitions", sorted(public & strong), sorted(required))
    print("PASS Swift 6 client and 9 required names in the ARM64 localization object")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--thin", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        run(args.thin, Path(tmp))
