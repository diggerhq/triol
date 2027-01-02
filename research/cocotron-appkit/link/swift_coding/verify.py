# SPDX-License-Identifier: Apache-2.0
"""Check both callers, host behavior, ARM64 client ABI or the combined SDK image."""
import argparse
import csv
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.swift_data import check
from link.swift_data.files import verify as data
from link.swift_foundation.build import ID, SOURCE, digest, exports, output, probe
from link.swift_interface import prepare

DOCK = "a2bbcccb2c613538a64a5a6a13e34a745b01b8089fdf0f82483b6db650558e7c"
PREFIX = ("_$s10Foundation11JSONEncoderC", "_$s10Foundation11JSONDecoderC",
          "_$sSo15NSKeyedArchiverC10FoundationE", "_$sSo17NSKeyedUnarchiverC10FoundationE",
          "_$sSo7NSCoderC10FoundationE")
require = probe.require_equal
COMMON = [HERE / name for name in ("Archive.swift", "Decode.swift", "Encode.swift")]
FLAGS = [x for f in check.FEATURES for x in ("-enable-experimental-feature", f)]


def demand(main, dock):
    names = set()
    for path, sha, ordinal, slots in [
        (main, check.ARM, 4, [410, 411, 412, 594, 595, 596, 602]),
        (dock, DOCK, 1, [29, 30, 31]),
    ]:
        require("slice", digest(path), sha)
        arm = path.read_bytes()
        dep = probe.macho.read(arm)["dylibs"][ordinal - 1]
        require("Foundation", (dep["name"], dep["kind"]), (ID, "load"))
        matches = {i: name for i, (name, o, weak) in enumerate(probe.chained(arm))
                   if o == ordinal and not weak and name.startswith(PREFIX)}
        require(str(path), sorted(matches), slots)
        names.update(matches.values())
    with (HERE.parents[2] / "v2-demand/matrix.tsv").open() as stream:
        recorded = {row["symbol"] for row in csv.DictReader(stream, delimiter="\t")
                    if row["lib"] == ID and row["symbol"].startswith(PREFIX)
                    and "ghostty" in row["app_ids"].split(",")}
    require("matrix", names, recorded)
    require("coding imports", len(names), 10)
    print("PASS 7 main + 3 DockTilePlugin strong imports", flush=True)
    return names


def run(*args):
    subprocess.run(args, check=True, timeout=180)


def host(repo, work):
    libs = []
    for module, args in [
        ("SwiftBytes", ["-D", "NO_CSHIMS", "-D", "DATA_LEGACY_ABI", *FLAGS,
                        check.HERE / "Platform.swift", *check.sources(repo, work)]),
        ("TirolCodingHost", [HERE / "Host.swift", *COMMON]),
    ]:
        lib = work / f"lib{module}.so"
        run("swiftc", "-I", work, "-module-name", module, "-emit-library", "-emit-module",
            "-enable-library-evolution", "-emit-module-path", work / f"{module}.swiftmodule",
            *args, *libs, "-o", lib)
        libs.append(lib)
    client = work / "client"
    run("swiftc", "-I", work, HERE / "tests/Client.swift", *libs, "-o", client)
    run(client)
    run("swift", HERE / "tests/ArchiveControl.swift")


def arm(repo, url, names, work):
    # Same declaration-only environment as the Data file tests.
    target = "arm64-apple-macosx27.0"
    prepare(work, target)
    interface = work / "Swift.swiftmodule/arm64-apple-macos.swiftinterface"
    with interface.open("a") as f:
        f.write("\n@frozen public struct AutoreleasingUnsafeMutablePointer<Pointee> "
                "{ public let _rawValue: Builtin::RawPointer }\n")
    inc = data.HERE / "tests/diagnostic"
    (work / "objc").mkdir()
    (work / "objc/NSObject.h").write_text((inc / "objc/NSObject.h").read_text().replace(
        "@end", "+ (Class _Nonnull)class;\n- (BOOL)isKindOfClass:(Class _Nonnull)cls;\n@end"))
    (work / "module.modulemap").write_bytes((check.HERE / "darwin/module.modulemap").read_bytes())
    (work / "libc.h").write_bytes((inc / "libc.h").read_bytes())
    for header in ("errno", "fcntl", "stdio", "stdlib", "unistd"):
        (work / f"{header}.h").write_text('#include "libc.h"\n')
    swift = ["swiftc", "-frontend", "-target", target, "-I", work, "-I", check.HERE / "bridge",
             "-I", data.HERE, "-I", url, "-I", HERE, "-disable-implicit-concurrency-module-import",
             "-disable-implicit-string-processing-module-import"]
    obj = work / "Foundation.o"
    run(*swift, "-D", "NO_TYPED_MALLOC", "-D", "NO_CSHIMS", "-D", "DATA_LEGACY_ABI",
        "-module-name", "Foundation", "-enable-library-evolution", "-parse-as-library",
        "-O", *FLAGS, SOURCE, url / "URL.swift", check.HERE / "Platform.swift",
        *check.sources(repo, work), check.HERE / "bridge/Bridge.swift", data.HERE / "DataFiles.swift",
        *COMMON, HERE / "DarwinWire.swift", "-emit-module-path", work / "Foundation.swiftmodule",
        "-emit-object", "-o", obj)
    public = {line.split()[-1] for line in output("llvm-nm", "-gmU", obj)
              if "private external" not in line}
    require("missing definitions", sorted(names - public), [])
    ir = work / "client.ll"
    run(*swift, "-module-name", "CodingClient", "-O", "-emit-ir",
        HERE / "tests/Consumer.swift", "-o", ir)
    lines = ir.read_text().splitlines()
    for name in names:
        decl, = [s for s in lines if s.startswith("declare swiftcc") and name[1:] in s]
        throwing = any(key in name for key in ("FTj", "encodeEncodable", "unarchivedObject"))
        require(name, "swifterror" in decl, throwing)
        if "EncoderC6encode" in name:
            require(name, "swiftcc { i64, i64 }" in decl, True)
        if "DecoderC6decode" in name:
            require(name, "sret(%swift.opaque)" in decl and decl.count("i64") == 2, True)
    print("PASS ARM64 definitions and independent client ABI for 10 coding imports")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("main", type=Path)
    parser.add_argument("dock", type=Path)
    parser.add_argument("--url", type=Path, help="also compile ARM64 with #862 swift_url")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--repo", type=Path)
    mode.add_argument("--image", type=Path)
    args = parser.parse_args()
    names = demand(args.main, args.dock)
    if args.image:
        data.image(args.image, data.demand(args.main))
        api = exports(args.image)
        classes = {"_OBJC_CLASS_$_" + n for n in ("NSKeyedArchiver", "NSKeyedUnarchiver",
                                                   "NSCoder", "NSJSONSerialization")}
        require("missing direct exports", sorted(n for n in names | classes if api.get(n) != "direct"), [])
        print("PASS 10 coding exports and ObjC providers")
    else:
        with tempfile.TemporaryDirectory() as tmp:
            host(args.repo, Path(tmp))
        if args.url:
            with tempfile.TemporaryDirectory() as tmp:
                arm(args.repo, args.url, names, Path(tmp))
