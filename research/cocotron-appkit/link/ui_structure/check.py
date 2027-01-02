# SPDX-License-Identifier: Apache-2.0
"""Host-only structural views and signed ARM64 client layout checks."""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.appkit import exports
from link.check import digest, output, probe
from link.shortcuts.check import CORE, LIB
from link.strict import CF, CT, FD, OBJC, SYSTEM
from link.swiftui_combined.sdk import omit, write_names

require = probe.require_equal
STRUCTURE = HERE / "Structure.swift"


def native(work, numeric, sources):
    local = work / "linux"
    local.mkdir()
    for name in ("CoreGraphics.swiftmodule", "libCoreGraphics.so"):
        (local / name).symlink_to(numeric / "linux" / name)
    swift = ["swiftc", "-swift-version", "6", "-I", local, "-L", local, "-lCoreGraphics"]
    subprocess.run([*swift, "-enable-library-evolution", "-emit-library", "-emit-module",
                    "-module-name", "SwiftUI", STRUCTURE, *sources, "-o", "libSwiftUI.so"],
                   cwd=local, check=True)
    subprocess.run([*swift, "-lSwiftUI", HERE / "Client.swift", "-o", "client"], cwd=local, check=True)
    subprocess.run([local / "client"], env=dict(os.environ, LD_LIBRARY_PATH=str(local)), check=True)


def fixups(image):
    return [s.split() for s in output("llvm-objdump", "--macho", "--dyld-info", image)
            if s.startswith("__")]


def layout(ir):
    for name, size in {"emptySize": 0, "erasedSize": 8, "groupSize": 32, "tupleSize": 40,
                       "choiceSize": 33, "choiceStride": 40, "emptyChoiceSize": 1}.items():
        marker = f'@"$s6Layout{len(name)}{name}SiyF"()'
        body = ir.split(marker, 1)[1].split("\n}", 1)[0]
        require(name, body.splitlines()[-1].strip(), f"ret i64 {size}")
    require("AnyView direct result",
            'call swiftcc ptr @"$s7SwiftUI7AnyViewVyACxcAA0D0RzlufC"' in ir, True)
    require("TupleView indirect result",
            'call swiftcc void @"$s7SwiftUI9TupleViewVyACyxGxcfC"(ptr noalias sret(' in ir, True)


def run(cache, runtime, sdk, src, thin, key, values, environment, numeric, base, direct_dir, prior,
        work, font, color, text, view):
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    arm = thin.read_bytes()
    require("ordinal 22", probe.macho.read(arm)["dylibs"][21]["name"], LIB)
    strong = {n for n, o, w in probe.chained(arm) if o == 22 and not w}
    group = set((HERE / "imports.txt").read_text().splitlines())
    names = exports(prior / "SwiftUI") | group
    require("demand", (len(strong), len(group), len(names & strong)), (654, 15, 273))
    sources = [view / "View.swift", text / "Text.swift", key, direct_dir / "Color.swift",
               direct_dir / "Font.swift", values, environment]
    lib = runtime / "install/lib/swift"
    ids = [CORE, OBJC, SYSTEM, "/usr/lib/swift/libswiftCoreGraphics.dylib",
           "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit", FD, CF,
           "/usr/lib/swift/libswift_Concurrency.dylib", CT]
    providers = [lib / Path(CORE).name, sdk / OBJC[1:], sdk / SYSTEM[1:],
                 numeric / Path(ids[3]).name, sdk / ids[4][1:], sdk / FD[1:], sdk / CF[1:],
                 lib / Path(ids[7]).name, sdk / CT[1:]]
    direct = direct_dir / "Direct.o"
    witness = prior / "View.o"
    objects = [base / f"{name}.o" for name in ("Shortcuts", "BindingState", "Constants", "Values")]
    pins = json.loads((prior / "inputs.json").read_text())
    for path in [*sources, direct, witness, *objects, *providers]:
        require(path.name, digest(path), pins[path.name])
    work.mkdir()
    native(work, numeric, sources)
    api = work / "exports"
    write_names(api, names)
    require("combined names", digest(api), "458e7071b9e09f68802833d893093a233d1da2e14582545e16dbbd021788ca2f")

    darling = src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    frameworks = darling / "System/Library/Frameworks"
    res = runtime / "res"
    obj = work / "Structure.o"
    compiler = [
        cache / "tc/usr/bin/swiftc", "-frontend", "-swift-version", "6", "-target",
        "arm64-apple-macosx27.0", "-resource-dir", res, "-sdk", darling,
        "-disable-readonly-static-objects", "-module-cache-path", "cache",
        "-disable-implicit-string-processing-module-import", "-parse-as-library",
        "-enable-library-evolution", "-O", "-I", numeric,
        "-Xcc", f"-F{frameworks}", "-Xcc", f"-F{frameworks}/CoreServices.framework/Frameworks",
        "-Xcc", "-fno-implicit-module-maps", "-Xcc", "-DTARGET_OS_WASI=0",
        "-Xcc", f"-fmodule-map-file={res}/shims/module.modulemap",
        "-Xcc", f"-fmodule-map-file={color}/module.modulemap",
        "-Xcc", f"-fmodule-map-file={font}/module.modulemap",
    ]
    env = dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs"))

    def compile_module(name, *args):
        subprocess.run([*compiler, "-module-name", name, *args], cwd=work, check=True, env=env)

    compile_module("SwiftUI", "-emit-loaded-module-trace-path", "trace.json", "-emit-object",
                   "-primary-file", STRUCTURE, *sources, "-o", obj.name)
    compile_module("SwiftUI", "-emit-module", STRUCTURE, *sources, "-o", "SwiftUI.swiftmodule")
    compile_module("Layout", "-I", work, "-emit-ir", HERE / "Layout.swift", "-o", "Layout.ll")
    layout((work / "Layout.ll").read_text())
    loaded = json.loads((work / "trace.json").read_text())["swiftmodules"]
    expected = {(lib / f"{m}.swiftmodule/arm64-apple-macos.swiftmodule").resolve()
                for m in ("Swift", "_Concurrency")}
    require("modules", {Path(p).resolve() for p in loaded}, expected | {numeric / "CoreGraphics.swiftmodule"})
    require("new definitions", set(output("llvm-nm", "-gjU", obj)) & strong, group)
    image = work / "SwiftUI"
    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
          "-syslibroot", sdk, "-Z", "-ignore_auto_link", "-no_uuid", "-fixup_chains",
          "-adhoc_codesign", "-undefined", "error", "--error-limit=0", "-dylib",
          "-compatibility_version", "1", "-current_version", "1", "-install_name", LIB,
          "-exported_symbols_list", api, direct, witness]
    subprocess.run([*ld, obj, *objects, *providers, "-o", image], check=True)
    omit([*ld, *objects, *providers], work / "without-structure", group)
    require("exports", exports(image), names)
    data = image.read_bytes()
    meta = probe.macho.read(data)
    require("image", (meta["id"], meta["subtype"], meta["filetype"], meta["fixups"],
                      meta["signature"]["kind"]), (LIB, "arm64", "dylib", "chained", "linker-signed"))
    require("loads", [(d["name"], d["kind"]) for d in meta["dylibs"]], [(n, "load") for n in ids])
    bindings = probe.chained(data)
    old = probe.chained((prior / "SwiftUI").read_bytes())
    delta = Counter(bindings) - Counter(old)
    require("lost imports", Counter(old) - Counter(bindings), Counter())
    require("additional Swift Core names", (len(delta), sum(delta.values())), (20, 20))
    require("new providers", {(o, w) for _, o, w in delta}, {(1, False)})
    require("missing Swift definitions", {n for n, _, _ in delta} - exports(providers[0]), set())
    require("positive strong imports", sum(o > 0 and not w for _, o, w in bindings), 258)
    rows = fixups(image)
    require("fixups", Counter(r[4] for r in rows), {"bind": 316, "rebase": 874})
    require("bind names", {r[-1] for r in rows if r[4] == "bind"}, {n for n, _, _ in bindings})
    write_names(work / "additional", {n for n, _, _ in delta})
    write_names(work / "remaining", strong - names)
    paths = [thin, *sources, STRUCTURE, direct, witness, obj, *objects, *providers]
    (work / "inputs.json").write_text(json.dumps({p.name: digest(p) for p in paths}, indent=2) + "\n")
    print("PASS", digest(image), "273 exports, 258 imports, 381 remaining")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "runtime", "sdk", "src", "thin", "key", "values", "environment",
                "numeric", "base", "direct_dir", "prior", "work"):
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    for group in ("color", "font", "text", "view"):
        parser.add_argument("--" + group, type=lambda p: Path(p).resolve(), default=HERE.parent / ("ui_" + group))
    run(**vars(parser.parse_args()))
