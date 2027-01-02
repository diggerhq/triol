# SPDX-License-Identifier: Apache-2.0
"""Compile the complete Data slice into one ARM64 Foundation object only."""
import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from verify import HERE, SOURCE, check, demand, output, require
from link.swift_interface import prepare


def inspect(repo, url, names, work):
    target = "arm64-apple-macosx27.0"
    prepare(work, target)
    # With ObjC interop Swift checks for this nominal declaration even for
    # ordinary C pointer conversions. No code here uses autoreleasing pointers.
    interface = work / "Swift.swiftmodule/arm64-apple-macos.swiftinterface"
    with interface.open("a") as f:
        f.write("\n@frozen public struct AutoreleasingUnsafeMutablePointer<Pointee> "
                "{ public let _rawValue: Builtin::RawPointer }\n")
    inc = HERE / "tests/diagnostic"
    (work / "module.modulemap").write_text((HERE.parent / "darwin/module.modulemap").read_text())
    (work / "libc.h").write_bytes((inc / "libc.h").read_bytes())
    for header in ("errno", "fcntl", "stdio", "stdlib", "unistd"):
        (work / f"{header}.h").write_text('#include "libc.h"\n')
    swift = ["swiftc", "-frontend", "-target", target, "-I", work, "-I", inc,
             "-I", HERE.parent / "bridge", "-I", HERE, "-I", url,
             "-disable-implicit-concurrency-module-import",
             "-disable-implicit-string-processing-module-import"]
    flags = [x for f in check.FEATURES for x in ("-enable-experimental-feature", f)]
    sources = [SOURCE, url / "URL.swift", HERE.parent / "Platform.swift",
               *check.sources(repo, work), HERE.parent / "bridge/Bridge.swift",
               HERE / "DataFiles.swift"]
    obj = work / "Foundation.o"
    subprocess.run([*swift, "-D", "NO_TYPED_MALLOC", "-D", "NO_CSHIMS", "-D", "DATA_LEGACY_ABI",
                    "-module-name", "Foundation", "-enable-library-evolution",
                    "-parse-as-library", "-O", *flags, *sources, "-emit-module-path",
                    work / "Foundation.swiftmodule", "-emit-object", "-o", obj],
                   check=True)
    public = {line.split()[-1] for line in output("llvm-nm", "-gmU", obj)
              if "private external" not in line}
    require("missing direct definitions", sorted(names - public), [])
    ir = work / "Consumer.ll"
    subprocess.run([*swift, "-module-name", "DataClient", "-O", "-emit-ir",
                    HERE / "tests/Consumer.swift", "-o", ir], check=True)
    lines = ir.read_text().splitlines()
    for op, result in [("10contentsOf", "{ i64, i64 }"), ("5write", "void")]:
        symbol, = [name for name in names if "4DataV" + op in name]
        decl, = [s for s in lines if s.startswith("declare swiftcc") and symbol[1:] in s]
        require(op, f"swiftcc {result} " in decl and "(ptr" in decl
                and decl.count("i64") == 3 and "swifterror" in decl, True)
    print("PASS ARM64 object only: 14 Data + 7 storage definitions and client ABI")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("thin", "repo", "url"):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        inspect(args.repo, args.url, demand(args.thin), Path(tmp))
