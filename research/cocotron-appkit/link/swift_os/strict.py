# SPDX-License-Identifier: Apache-2.0
"""Opt-in ARM64 libswiftos link against source-built Tirol dependencies."""
import argparse
import hashlib
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from swift_os import check as overlay
from swift_os_provider import check as provider

probe = overlay.probe
require = probe.require_equal
CORE = "/usr/lib/swift/libswiftCore.dylib"
OBJC = "/usr/lib/libobjc.A.dylib"
TRACE = "/usr/lib/system/libsystem_trace.dylib"
KERNEL = "/usr/lib/system/libsystem_kernel.dylib"
ARC = {"_objc_retain", "_objc_release"}
OS_IMPORTS = {TRACE: {"_os_log_create", "__os_log_impl"}, OBJC: ARC,
              CORE: provider.CORE_IMPORTS}
TRACE_IMPORTS = {KERNEL: {"_write"},
                 OBJC: ARC | {"_objc_msgSend", "__objc_empty_cache",
                              "_OBJC_CLASS_$_NSObject", "_OBJC_METACLASS_$_NSObject"}}


def bindings(path, expected):
    data = path.read_bytes()
    deps = probe.macho.read(data)["dylibs"]
    require("two-level namespace", bool(probe.macho.Buf(data).u32(24) & 0x80), True)
    require("strong dependencies", sorted((d["name"], d["kind"]) for d in deps),
            sorted((name, "load") for name in expected))
    actual = []
    for name, ordinal, weak in probe.chained(data):
        if not 1 <= ordinal <= len(deps):
            raise ValueError(f"{name}: special or out-of-range ordinal {ordinal}")
        actual.append((name, deps[ordinal - 1]["name"], weak))
    wanted = [(name, owner, False) for owner, names in expected.items() for name in names]
    require(f"{path.name} import owners", sorted(actual), sorted(wanted))
    print(f"PASS {path.name} has {len(wanted)} strong imports with expected owners")


def link(work, obj, trace, objc, core):
    dylib = work / "libswiftos.dylib"
    command = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
               "-dylib", "-install_name", overlay.LIB, "-current_version", "1",
               "-compatibility_version", "1", "-fixup_chains", "-no_uuid", "-Z",
               "-ignore_auto_link", "-undefined", "error", obj, trace, objc, "-o", dylib]
    provider.missing_core(command)
    print("PASS omitting L15 leaves exactly three unresolved Swift Core symbols")
    overlay.run(*command, core)
    return dylib


def verify(work, swift_work, arm):
    required = overlay.imports(arm)
    require("Ghostty imports", len(required), 8)
    overlay.run(overlay.ROOT / "runtime/swift/check.sh", swift_work)
    core = swift_work / "install-core/lib/swift/libswiftCore.dylib"
    trace, objc, kernel = provider.arm64(work, None, None, overlay.ROOT / "runtime/oslog")
    bindings(trace, TRACE_IMPORTS)
    dylib = link(work, overlay.build_object(work), trace, objc, core)
    overlay.verify_exports(dylib, required)
    bindings(dylib, OS_IMPORTS)
    # Count actual bind sites independently of the chained import table.
    sites = []
    for row in overlay.output("llvm-objdump", "--macho", "--dyld-info", dylib).splitlines():
        fields = row.split()
        if len(fields) >= 5 and fields[4] == "bind":
            require("GOT bind", (fields[1], fields[5]), ("__got", "0x0"))
            sites.append(fields[-1])
    require("seven live bindings", sorted(sites), sorted(set.union(*OS_IMPORTS.values())))
    for path, name, minimum in [(kernel, KERNEL, 14), (objc, OBJC, 14),
                                (trace, TRACE, 14), (dylib, overlay.LIB, 27)]:
        info = probe.macho.read(path.read_bytes())
        require("target", (info["id"], info["subtype"], info["platform"], info["minos"]),
                (name, "arm64", "macos", f"{minimum}.0.0"))
    # L15's own P2 checks both platform records on the zippered Core dylib.
    require("Ghostty minimum", probe.macho.read(arm)["minos"], "13.0.0")
    print("LIMIT macOS minimums: Ghostty 13, R01/L04/trace 14, L15/strict overlay 27")
    print("PASS strict link, seven GOT bindings, SHA-256", hashlib.sha256(dylib.read_bytes()).hexdigest())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path, help="fresh directory outside the checkout")
    parser.add_argument("swift_work", type=Path, help="completed L15 build directory")
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--thin", type=Path)
    source.add_argument("--download", action="store_true")
    args = parser.parse_args()
    work = args.work.resolve()
    if work.is_relative_to(overlay.ROOT):
        parser.error("use scratch outside the checkout")
    work.mkdir()
    arm = args.thin.read_bytes() if args.thin else probe.pinned_main(work, args.download)[1]
    verify(work, args.swift_work.resolve(), arm)
