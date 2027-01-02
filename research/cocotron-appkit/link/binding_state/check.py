# SPDX-License-Identifier: Apache-2.0
"""Compare strong chained imports with the standalone SwiftUI implementation."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[3] / "integration/ghostty"))
import probe

LIB = "/System/Library/Frameworks/SwiftUI.framework/Versions/A/SwiftUI"
PREFIX = ("_$s7SwiftUI5StateV", "_$s7SwiftUI7BindingV")


def output(*args):
    return subprocess.check_output(args, text=True)


def imports(arm):
    probe.require_equal("slice", hashlib.sha256(arm).hexdigest(), probe.PIN["sha256"])
    dep = probe.macho.read(arm)["dylibs"][21]
    probe.require_equal("ordinal 22", (dep["name"], dep["kind"]), (LIB, "load"))
    rows = sorted(row for row in probe.chained(arm) if row[0].startswith(PREFIX))
    names = (HERE / "imports.txt").read_text().splitlines()
    probe.require_equal("strong imports", rows, [(name, 22, False) for name in names])
    return set(names)


def host(work, required):
    lib = work / "libSwiftUI.so"
    subprocess.run(["swiftc", "-emit-module", "-emit-library", "-enable-library-evolution",
                    "-module-name", "SwiftUI", HERE / "BindingState.swift", "-o", lib],
                   cwd=work, check=True)
    exports = {"_" + s for s in output("llvm-nm", "-D", "-gUj", lib).splitlines()}
    probe.require_equal("missing Linux definitions", sorted(required - exports), [])
    client = work / "client"
    subprocess.run(["swiftc", "-I", work, "-L", work, "-lSwiftUI", HERE / "Client.swift",
                    "-Xlinker", "-rpath", "-Xlinker", work, "-o", client], check=True)
    subprocess.run([client], check=True)


def cross(work, required):
    # Type-check against the open-source toolchain's interface, without an SDK.
    # Drop only unsupported availability and x86 Float80 implementation details.
    paths = json.loads(output("swiftc", "-print-target-info"))["paths"]
    root = Path(paths["runtimeResourcePath"])
    interface = root / "linux/Swift.swiftmodule/x86_64-unknown-linux-gnu.swiftinterface"
    target = "arm64-apple-macosx14.0"
    text = interface.read_text().replace("-target x86_64-unknown-linux-gnu", "-target " + target)
    text = re.sub(r"(?m)^@backDeployed\(.*\)\n", "", text)
    for signature, helper in [
        ("formRemainder(dividingBy other: Swift::Float80)", "_stdlib_remainderl"),
        ("formSquareRoot()", "_stdlib_squareRootl"),
    ]:
        declaration = "public mutating func " + signature
        pattern = (r"(?m)^  @[^\n]+" + re.escape(declaration) +
                   r" \{\s+self = " + helper + r"\([^\n]*\)\s+\}")
        text, count = re.subn(pattern, "  " + declaration, text)
        probe.require_equal(helper, count, 1)
    module = work / "Swift.swiftmodule"
    module.mkdir()
    (module / "arm64-apple-macos.swiftinterface").write_text(text)
    obj = work / "SwiftUI.o"
    subprocess.run(["swiftc", "-frontend", "-O", "-target", target, "-I", work,
                    "-disable-objc-interop", "-disable-implicit-concurrency-module-import",
                    "-disable-implicit-string-processing-module-import", "-emit-object",
                    "-parse-as-library", "-enable-library-evolution", "-module-name", "SwiftUI",
                    HERE / "BindingState.swift", "-o", obj], check=True)
    symbols = output("llvm-nm", "-gmU", obj).splitlines()
    public = {row.split()[-1] for row in symbols if "private external" not in row}
    probe.require_equal("missing Mach-O definitions", sorted(required - public), [])
    print(f"PASS {len(required)} strong Ghostty imports matched ARM64 Mach-O definitions")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--thin", type=Path)
    source.add_argument("--download", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        arm = args.thin.read_bytes() if args.thin else probe.pinned_main(work, args.download)[1]
        required = imports(arm)
        host(work, required)
        cross(work, required)
