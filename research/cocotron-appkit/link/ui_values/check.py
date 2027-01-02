# SPDX-License-Identifier: Apache-2.0
"""Match resilient value definitions to the pinned SwiftUI imports."""
import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.check import digest, output, probe
from link.swift_interface import prepare

FAMILIES = {
    "ColorScheme": 4, "ControlSize": 4, "DropOperation": 3, "DropProposal": 2,
    "TextAlignment": 1, "MoveCommandDirection": 4, "AccessibilityAdjustmentDirection": 3,
    "RoundedCornerStyle": 4, "CoordinateSpace": 2, "BlendMode": 2, "SubmitTriggers": 2,
}


def run(thin, work):
    probe.require_equal("Ghostty", digest(thin), probe.PIN["sha256"])
    arm = thin.read_bytes()
    dep = probe.macho.read(arm)["dylibs"][21]
    probe.require_equal("SwiftUI", (dep["name"], dep["kind"]),
                        ("/System/Library/Frameworks/SwiftUI.framework/Versions/A/SwiftUI", "load"))
    demand = {n for n, i, weak in probe.chained(arm) if i == 22 and not weak}
    required = set()
    for name, count in FAMILIES.items():
        symbols = {n for n in demand if n.startswith(f"_$s7SwiftUI{len(name)}{name}")}
        probe.require_equal(name, len(symbols), count)
        required.update(symbols)
    flags = ["-swift-version", "6", "-enable-library-evolution", "-module-name", "SwiftUI", HERE/"Values.swift"]
    lib = work/"libSwiftUI.so"
    subprocess.run(["swiftc", "-emit-module", "-emit-library", *flags, "-o", lib], cwd=work, check=True)
    client = work/"client"
    subprocess.run(["swiftc", "-swift-version", "6", "-I", work, "-L", work, "-lSwiftUI", HERE/"Client.swift",
                    "-Xlinker", "-rpath", "-Xlinker", work, "-o", client], check=True)
    subprocess.run([client], check=True)
    target = "arm64-apple-macosx14.0"
    prepare(work, target)
    obj = work/"Values.o"
    subprocess.run(["swiftc", "-frontend", "-O", "-target", target, "-I", work,
                    "-disable-objc-interop", "-disable-implicit-concurrency-module-import",
                    "-disable-implicit-string-processing-module-import", "-emit-object",
                    "-parse-as-library", *flags, "-o", obj], check=True)
    public = {row.split()[-1] for row in output("llvm-nm", "-gmU", obj) if "private external" not in row}
    probe.require_equal("missing ARM64 definitions", sorted(required - public), [])
    print("PASS native client and", len(required), "strong imports matched in ARM64 object")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--thin", type=Path, required=True)
    with tempfile.TemporaryDirectory() as tmp:
        run(parser.parse_args().thin, Path(tmp))
