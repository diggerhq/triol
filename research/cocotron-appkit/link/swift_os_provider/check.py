# SPDX-License-Identifier: Apache-2.0
"""Run ARC lifetime tests and strictly link the standalone ARM64 provider."""
import argparse
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(ROOT / "runtime/libsystem_kernel/tools"))
import run as kernel

FLAGS = ["clang", "-O2", "-Wall", "-Wextra", "-Werror", "-Wno-unused-command-line-argument"]
LINK = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
        "-dylib", "-compatibility_version", "1", "-current_version", "1", "-fixup_chains", "-no_uuid", "-Z"]
API = {"_os_log_create", "_os_log_type_enabled", "__os_log_impl",
       "_OBJC_CLASS_$_OS_os_log", "_OBJC_METACLASS_$_OS_os_log"}
RECORD = b"v=0|info|dev.tirol|startup|none|startup complete\n"


def check(label, actual, expected):
    if actual != expected:
        raise ValueError(f"{label}: got {actual!r}, expected {expected!r}")


def objects(work, flags, l10):
    flags = [*flags, "-I", l10]
    work.mkdir()
    result = []
    for unit in ("runtime", "decode"):
        obj = work / (unit + ".o")
        subprocess.run([*FLAGS, *flags, "-ffreestanding", "-fvisibility=hidden",
                        "-include", HERE / "Private.h", "-c", l10 / (unit + ".c"),
                        "-o", obj], check=True)
        result.append(obj)
    obj = work / "Provider.o"
    subprocess.run([*FLAGS, *flags, "-fobjc-arc", "-c", HERE / "Provider.m", "-o", obj],
                   check=True)
    return [*result, obj]


def host(work, libs, source, l10):
    flags = ["-fobjc-runtime=gnustep-2.0", "-fPIC"]
    objs = objects(work, flags, l10)
    if source:
        flags.append("-DSHARED_LABELS")
    client = work / "client"
    subprocess.run([*FLAGS, *flags, "-fobjc-arc", HERE / "Client.m", *objs,
                    *libs, "-o", client], check=True)
    for args, status in [([], 0), (["hold"], 71)]:
        result = subprocess.run([client, *args], capture_output=True, cwd=work)
        check("ARC exit", result.returncode, status)
        check("L10 stderr", result.stderr, RECORD)
        check("stdout", result.stdout, b"")
    print("PASS ARC lifetime, extra-owner control, labels, capacity and exact L10 line")

    if source:
        # Linux imports the C declaration as an opaque pointer. The ARC
        # lifetime test above owns the separate responsibility for releases.
        subprocess.run(["swiftc", "-O", "-import-objc-header", source / "Bridge.h",
                        "-emit-library", "-emit-module", "-module-name", "os",
                        source / "Logger.swift", *objs, *libs, "-o", work / "libos.so"],
                       check=True)
        swift = work / "swift-client"
        subprocess.run(["swiftc", "-I", work, "-L", work, "-los", "-Xlinker", "-rpath",
                        "-Xlinker", work, source / "Client.swift", "-o", swift], check=True)
        for args, count in [([], 1), (["repeat"], 101)]:
            result = subprocess.run([swift, *args], capture_output=True, check=True)
            check("Swift L10 stderr", result.stderr, RECORD * count)
        print("PASS Swift client to Objective-C provider to L10")


def arm64(work, objc, overlay, l10):
    objs = objects(work / "arm64", ["-target", "arm64-apple-macos14", "-ffreestanding",
                                     "-fno-stack-protector"], l10)
    if not objc:
        objc = work / "r01/libobjc.A.dylib"
        subprocess.run([sys.executable, "-IB", ROOT / "runtime/objc/tools/build.py",
                        "--out", objc.parent], check=True)
    system = kernel.build(str(work / "l04"), None)
    provider = work / "libsystem_trace.dylib"
    link = [*LINK, "-install_name", "/usr/lib/system/libsystem_trace.dylib",
            *objs, system, "-o", provider]
    omitted = subprocess.run(link, capture_output=True, text=True)
    if not omitted.returncode or "_OBJC_CLASS_$_NSObject" not in omitted.stderr:
        raise ValueError("omitting libobjc did not fail on NSObject")
    subprocess.run([*link, objc], check=True)
    exports = subprocess.check_output(["llvm-nm", "-gUj", provider], text=True)
    check("public symbols", set(exports.splitlines()), API)
    print("PASS strict ARM64 provider link, private L10 symbols and missing NSObject control")
    if overlay:
        missing_core([*LINK, "-ignore_auto_link", overlay, provider, objc,
                      "-o", work / "libswiftos.dylib"])
        print("BLOCKED overlay strict link on three Swift Core imports only")
    return provider, objc, Path(system)


CORE_IMPORTS = {"_swift_release", "_swift_bridgeObjectRelease",
                "_$sSS11utf8CStrings15ContiguousArrayVys4Int8VGvg"}


def missing_core(command):
    result = subprocess.run(command, capture_output=True, text=True)
    prefix = "ld64.lld: error: undefined symbol: "
    errors = [s for s in result.stderr.splitlines() if "error:" in s]
    check("Swift Core omitted", result.returncode, 1)
    check("remaining imports", {s.removeprefix(prefix) for s in errors}, CORE_IMPORTS)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("work", type=Path)
    parser.add_argument("--objc", type=Path, help="existing R01 libobjc.A.dylib")
    parser.add_argument("--swift-source", type=Path, help="optional #653 swift_os directory")
    parser.add_argument("--overlay", type=Path, help="optional #653 ARM64 os.o")
    parser.add_argument("--host-libs", nargs=2, help="paths to GNUstep Base and libobjc2")
    args = parser.parse_args()
    work = args.work.resolve()
    work.mkdir()
    # Pair the optional Swift client with the L10 implementation from its checkout.
    source = args.swift_source.resolve() if args.swift_source else None
    l10 = (source.parents[3] if source else ROOT) / "runtime/oslog"
    print("L10 source", l10)
    host(work / "host", args.host_libs or ["-lgnustep-base", "-lobjc"], source, l10)
    arm64(work, args.objc, args.overlay, l10)
