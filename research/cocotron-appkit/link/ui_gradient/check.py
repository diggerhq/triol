# SPDX-License-Identifier: Apache-2.0
"""Link a primary Swift gradient object with the unchanged Color experiment."""
import argparse
from collections import Counter
import json
import os
import re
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
SOURCE = HERE / "Gradient.swift"


def native(work, numeric, sources):
    local = work / "linux"
    local.mkdir()
    # Import only the numeric overlay, never the earlier Linux SwiftUI module.
    for name in ("CoreGraphics.swiftmodule", "libCoreGraphics.so"):
        (local / name).symlink_to(numeric / "linux" / name)
    swift = ["swiftc", "-swift-version", "6", "-I", local, "-L", local, "-lCoreGraphics"]
    subprocess.run([*swift, "-enable-library-evolution", "-emit-library", "-emit-module",
                    "-module-name", "SwiftUI", SOURCE, *sources, "-o", "libSwiftUI.so"],
                   cwd=local, check=True)
    subprocess.run([*swift, "-lSwiftUI", HERE / "Client.swift", "-o", "client"], cwd=local, check=True)
    subprocess.run([local / "client"], env=dict(os.environ, LD_LIBRARY_PATH=str(local)), check=True)


def check_abi(ir, names):
    # The pinned caller forwards the array pointer in x0. The outer
    # constructors take it directly and write five words through x8.
    for name in sorted(n for n in names if n.endswith("tcfC")):
        body = ir.split('@"' + name[1:] + '"(', 1)
        if len(body) != 2:
            raise ValueError(f"missing constructor {name}")
        result = body[0].splitlines()[-1]
        signature, code = body[1].split("\n", 1)
        code = code.split("\n}", 1)[0]
        if "8GradientV6colors" in name:
            require("direct array result", result, "define swiftcc ptr ")
            require("array identity", "ret ptr %0" in code, True)
            continue
        require(name, result, "define swiftcc void ")
        require("indirect outer result", "sret(" in signature, True)
        count = 3 if "AngularGradient" in name else 4
        args = ", ptr %1" + "".join(f", double %{i}" for i in range(2, 2 + count))
        require("direct gradient argument", args + ")" in signature, True)
        require("gradient at offset zero", "store ptr %1, ptr %0" in code, True)
        require("double offsets", re.findall(r"ptr %0, i64 (\d+)", code), ["8", "16", "24", "32"])
        require("stored doubles", code.count("store double"), 4)


def run(cache, runtime, sdk, src, thin, values, environment, numeric, base, animation, color, prior, work):
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    arm = thin.read_bytes()
    require("ordinal 22", probe.macho.read(arm)["dylibs"][21]["name"], LIB)
    strong = {n for n, o, w in probe.chained(arm) if o == 22 and not w}
    names = set((HERE / "imports.txt").read_text().splitlines())
    previous = exports(prior / "SwiftUI")
    require("demand", (len(strong), len(previous), len(names), len((previous | names) & strong)),
            (654, 211, 9, 220))
    sources = [color / "Color.swift", values, environment]
    objects = [prior / "Both.o", animation / "Animation.o",
               *(base / f"{name}.o" for name in ("Shortcuts", "BindingState", "Constants", "Values"))]
    lib = runtime / "install/lib/swift"
    appkit = "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit"
    ids = [CORE, OBJC, SYSTEM, "/usr/lib/swift/libswiftCoreGraphics.dylib", appkit,
           FD, CF, "/usr/lib/swift/libswift_Concurrency.dylib", CT]
    providers = [lib / Path(CORE).name, sdk / OBJC[1:], sdk / SYSTEM[1:],
                 numeric / Path(ids[3]).name, sdk / appkit[1:], sdk / FD[1:], sdk / CF[1:],
                 lib / Path(ids[7]).name, sdk / CT[1:]]
    pins = json.loads((prior / "inputs.json").read_text())
    for path in [*sources, *objects, *providers]:
        require(path.name, digest(path), pins[path.name])
    work.mkdir()
    native(work, numeric, sources)

    darling = src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    frameworks = darling / "System/Library/Frameworks"
    res = runtime / "res"
    obj = work / "Gradient.o"
    swift = [
        cache / "tc/usr/bin/swiftc", "-frontend", "-swift-version", "6", "-target",
        "arm64-apple-macosx27.0", "-resource-dir", res, "-sdk", darling,
        "-disable-readonly-static-objects", "-module-cache-path", "cache",
        "-disable-implicit-string-processing-module-import", "-parse-as-library",
        "-enable-library-evolution", "-O", "-module-name", "SwiftUI", "-I", numeric,
        "-Xcc", f"-F{frameworks}", "-Xcc", f"-F{frameworks}/CoreServices.framework/Frameworks",
        "-Xcc", "-fno-implicit-module-maps", "-Xcc", "-DTARGET_OS_WASI=0",
        "-Xcc", f"-fmodule-map-file={res}/shims/module.modulemap",
        "-Xcc", f"-fmodule-map-file={color}/module.modulemap",
        "-primary-file", SOURCE, *sources]
    env = dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs"))
    subprocess.run([*swift, "-emit-ir", "-o", "Gradient.ll"], cwd=work, check=True, env=env)
    check_abi((work / "Gradient.ll").read_text(), names)
    subprocess.run([*swift, "-emit-loaded-module-trace-path", "trace.json", "-emit-object",
                    "-o", obj.name], cwd=work, check=True, env=env)
    trace = json.loads((work / "trace.json").read_text())
    expected = {(lib / f"{m}.swiftmodule/arm64-apple-macos.swiftmodule").resolve()
                for m in ("Swift", "_Concurrency")}
    require("modules", {Path(p).resolve() for p in trace["swiftmodules"]},
            expected | {numeric / "CoreGraphics.swiftmodule"})
    require("gradient definitions", set(output("llvm-nm", "-gjU", obj)) & strong, names)
    api = work / "exports"
    write_names(api, previous | names)
    require("combined names", digest(api), "1c5893cc99f2e7fbbf5187d1d2087798a37770807d7b793cb05ac0c5d5bdd96d")
    image = work / "SwiftUI"
    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
          "-syslibroot", sdk, "-Z", "-ignore_auto_link", "-no_uuid", "-fixup_chains",
          "-adhoc_codesign", "-undefined", "error", "--error-limit=0", "-dylib",
          "-compatibility_version", "1", "-current_version", "1", "-install_name", LIB,
          "-exported_symbols_list", api]
    subprocess.run([*ld, obj, *objects, *providers, "-o", image], check=True)
    omit([*ld, *objects, *providers], work / "without-gradient", names)
    data = image.read_bytes()
    meta = probe.macho.read(data)
    require("image", (meta["id"], meta["subtype"], meta["filetype"], meta["fixups"],
                      meta["signature"]["kind"]), (LIB, "arm64", "dylib", "chained", "linker-signed"))
    require("loads", [(d["name"], d["kind"]) for d in meta["dylibs"]], [(n, "load") for n in ids])
    require("exports", exports(image), previous | names)
    bindings = probe.chained(data)
    old = probe.chained((prior / "SwiftUI").read_bytes())
    require("binding delta", Counter(bindings), Counter([*old, ("_$sBbWV", 1, False),
                                                      ("_atan2", 3, False), ("_hypot", 3, False)]))
    require("strong imports", sum(o > 0 and not w for _, o, w in bindings), 153)
    rows = [s.split() for s in output("llvm-objdump", "--macho", "--dyld-info", image)
            if s.startswith("__")]
    require("fixups", Counter(r[4] for r in rows), {"bind": 188, "rebase": 577})
    require("bound names", {r[-1] for r in rows if r[4] == "bind"}, {n for n, _, _ in bindings})
    (work / "inputs.json").write_text(json.dumps(
        {p.name: digest(p) for p in [thin, SOURCE, obj, *sources, *objects, *providers]}, indent=2) + "\n")
    write_names(work / "remaining", strong - previous - names)
    (work / "bindings.json").write_text(json.dumps(bindings, indent=2) + "\n")
    print("PASS", digest(image), "220 exports, 153 strong imports, 434 remaining")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "runtime", "sdk", "src", "thin", "values", "environment",
                "numeric", "base", "animation", "color", "prior", "work"):
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    run(**vars(parser.parse_args()))
