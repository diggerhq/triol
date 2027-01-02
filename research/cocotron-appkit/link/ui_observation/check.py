# SPDX-License-Identifier: Apache-2.0
"""Compile real Combine modules and check the object wrappers in isolation and with #720."""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import resource
import subprocess
import sys

HERE = Path(__file__).resolve().parent
LINK = HERE.parent
sys.path.insert(0, str(LINK.parent))
from link import combine
from link.appkit import exports
from link.check import digest, output, probe
from link.shortcuts.check import CORE, LIB
from link.strict import CF, CT, FD, OBJC, SYSTEM
from link.swiftui_combined.sdk import omit, write_names

require = probe.require_equal
TARGET = "arm64-apple-macosx27.0"


def native(work, headers, files, sources):
    local = work / "linux"
    local.mkdir()
    subprocess.run(["clang++", "-std=c++17", "-fPIC", "-I", headers, "-c",
                    headers.parent / "COpenCombineHelpers.cpp", "-o", "helpers.o"], cwd=local, check=True)
    swift = ["swiftc", "-I", headers, "-enable-library-evolution", "-emit-library", "-emit-module"]
    subprocess.run([*swift, "-whole-module-optimization", "-module-name", "Combine", *files,
                    "helpers.o", "-lstdc++", "-o", "libCombine.so"], cwd=local, check=True)
    flags = ["-swift-version", "6", "-I", local, "-L", local, "-lCombine"]
    subprocess.run([*swift, *flags, "-module-name", "SwiftUI", *sources, "-o", "libSwiftUI.so"],
                   cwd=local, check=True)
    subprocess.run(["swiftc", "-I", headers, *flags, "-lSwiftUI", HERE / "Client.swift",
                    "-o", "client"], cwd=local, check=True)
    env = dict(os.environ, LD_LIBRARY_PATH=str(local))
    subprocess.run([local / "client"], env=env, check=True)
    for case in ("--missing", "--removed"):
        result = subprocess.run([local / "client", case], env=env, capture_output=True)
        require(case, (result.returncode < 0, b"Missing environment object of type Model" in result.stderr),
                (True, True))


def compile_objects(a, headers, files, sources):
    work = a.work
    res = a.runtime / "res"
    swift = [a.cache / "tc/usr/bin/swiftc", "-frontend", "-O", "-target", TARGET,
             "-resource-dir", res, "-Xcc", f"-fmodule-map-file={res}/shims/module.modulemap",
             "-disable-readonly-static-objects", "-module-cache-path", work / "cache",
             "-I", headers, "-disable-implicit-string-processing-module-import",
             "-parse-as-library", "-enable-library-evolution"]
    env = dict(os.environ, LD_LIBRARY_PATH=str(a.cache / "hostlibs"))
    subprocess.run([*swift, "-sdk", a.runtime / "sysroot", "-module-name", "Combine",
                    "-emit-module", *files, "-o", work / "Combine.swiftmodule"], env=env, check=True)
    sdk = a.src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    module = [*swift, "-sdk", sdk, "-swift-version", "6", "-I", work, "-module-name", "SwiftUI",
              "-Xcc", "-fno-implicit-module-maps", "-Xcc", "-DTARGET_OS_WASI=0",
              "-Xcc", f"-fmodule-map-file={LINK}/ui_animation/module.modulemap",
              "-primary-file", *sources]
    obj = work / "Objects.o"
    subprocess.run([*module, "-emit-object", "-emit-loaded-module-trace-path", work / "trace.json",
                    "-o", obj], env=env, check=True)
    loaded = json.loads((work / "trace.json").read_text())["swiftmodules"]
    expected = {(a.runtime / f"install/lib/swift/{m}.swiftmodule/arm64-apple-macos.swiftmodule").resolve()
                for m in ("Swift", "_Concurrency")}
    require("Swift modules", {Path(p).resolve() for p in loaded}, expected | {work / "Combine.swiftmodule"})
    subprocess.run([*module, "-emit-ir", "-o", work / "Objects.ll"], env=env, check=True)
    ir = (work / "Objects.ll").read_text()
    for name, result in [("14ObservedObjectV12wrappedValueAC", "{ ptr, ptr }"),
                         ("14ObservedObjectV14projectedValue", "ptr"),
                         ("17EnvironmentObjectVAC", "{ i64, i64 }"),
                         ("17EnvironmentObjectV5error", "void")]:
        require(name, f'define swiftcc {result} @"$s7SwiftUI{name}' in ir, True)
    member = next(line for line in ir.splitlines() if line.startswith("define swiftcc void")
                  and "14ObservedObjectV7WrapperV13dynamicMember" in line)
    require("Binding return", "sret(%swift.opaque)" in member, True)
    return obj


def run(a):
    require("Ghostty", digest(a.thin), probe.PIN["sha256"])
    arm = a.thin.read_bytes()
    require("ordinal 22", probe.macho.read(arm)["dylibs"][21]["name"], LIB)
    strong = {n for n, o, w in probe.chained(arm) if o == 22 and not w}
    group = set((HERE / "imports.txt").read_text().splitlines())
    prior = exports(a.transaction / "SwiftUI")
    require("strong demand", (len(strong), len(prior), len(group), len((prior | group) & strong)),
            (654, 273, 7, 280))
    combined = a.transaction / "Combined.o"
    animation = a.transaction / "Animation.swift"
    require("combined", digest(combined), "3ce364010617b84ab96703a20754e86c8b2a44272758ca1cbfe3a1ef7829e2c6")
    require("animation", digest(animation), "86973f31d50a1bb0d6f217167f73148064fd5c5364bf92727b686ff1f7466d0a")
    require("Combine", digest(a.combine), "f31be07b035ec74b75fd5e3f4b6b8c20e3efeb9fb779ca0f567bf66250e640f3")
    sources = [HERE / "Objects.swift", a.binding, animation, LINK / "ui_values/Values.swift",
               LINK / "ui_environment/Environment.swift"]
    pins = json.loads((a.pins).read_text())
    for path in (a.binding, *sources[3:]):
        require(path.name, digest(path), pins[path.name])
    work = a.work
    work.mkdir()
    files = combine.extract_sources(work)
    headers = work / "COpenCombineHelpers/include"
    obj = compile_objects(a, headers, files, sources)
    require("new names", set(output("llvm-nm", "-gjU", obj)) & strong, group)
    api = work / "exports"
    write_names(api, prior | group)
    lib = a.runtime / "install/lib/swift"
    ids = [CORE, OBJC, SYSTEM, "/usr/lib/swift/libswiftCoreGraphics.dylib",
           "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit", FD, CF,
           "/usr/lib/swift/libswift_Concurrency.dylib", CT]
    providers = [lib / Path(CORE).name, a.sdk / OBJC[1:], a.sdk / SYSTEM[1:],
                 a.numeric / Path(ids[3]).name, a.sdk / ids[4][1:], a.sdk / FD[1:], a.sdk / CF[1:],
                 lib / Path(ids[7]).name, a.sdk / CT[1:]]
    objects = [a.base / n for n in ("Shortcuts.o", "Constants.o", "Values.o")]
    for path in [*objects, *providers]:
        require(path.name, digest(path), pins[path.name])
    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
          "-syslibroot", a.sdk, "-Z", "-ignore_auto_link", "-no_uuid", "-fixup_chains",
          "-adhoc_codesign", "-undefined", "error", "--error-limit=0", "-dylib",
          "-compatibility_version", "1", "-current_version", "1", "-install_name", LIB,
          *objects, *providers, combined, "-exported_symbols_list", api]
    image = work / "SwiftUI"
    subprocess.run([*ld, obj, a.combine, "-o", image], check=True)
    require("exports", exports(image), prior | group)
    meta = probe.macho.read(image.read_bytes())
    require("image", (meta["id"], meta["subtype"], meta["filetype"], meta["fixups"],
                      meta["signature"]["kind"]), (LIB, "arm64", "dylib", "chained", "linker-signed"))
    require("loads", [(d["name"], d["kind"]) for d in meta["dylibs"]],
            [(n, "load") for n in [*ids, combine.LIB]])
    bindings = probe.chained(image.read_bytes())
    require("imports", (len(bindings), all(o > 0 and not w for _, o, w in bindings)), (273, True))
    needed = {n for n, o, _ in bindings if o == 10}
    require("Combine bindings", (len(needed), needed - exports(a.combine)), (6, set()))
    rows = [s.split() for s in output("llvm-objdump", "--macho", "--dyld-info", image) if s.startswith("__")]
    require("fixups", Counter(r[4] for r in rows), {"bind": 330, "rebase": 890})
    require("bind names", {r[-1] for r in rows if r[4] == "bind"}, {n for n, _, _ in bindings})
    omit([*ld, obj], work / "without-combine", needed)
    omit([*ld, a.combine], work / "without-objects", group)
    write_names(work / "remaining", strong - prior - group)
    native(work, headers, files, sources)
    print("PASS", digest(image), "280 exports, 273 strong imports, 374 remaining")


if __name__ == "__main__":
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "runtime", "sdk", "src", "thin", "numeric", "base", "transaction",
                "pins", "binding", "combine", "work"):
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    run(parser.parse_args())
