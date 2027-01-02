# SPDX-License-Identifier: Apache-2.0
"""Host-only SwiftUI Color checks. Reuse the real numeric overlay and prior value objects."""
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
APP = "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit"
CG = "/usr/lib/swift/libswiftCoreGraphics.dylib"
CONCURRENCY = "/usr/lib/swift/libswift_Concurrency.dylib"
COLOR = HERE / "Color.swift"


def native(work, values, environment):
    swift = ["swiftc", "-swift-version", "6"]
    subprocess.run([*swift, "-enable-library-evolution", "-emit-library", "-emit-module",
                    "-module-name", "SwiftUI", COLOR, values, environment, "-o", "libSwiftUI.so"],
                   cwd=work, check=True)
    subprocess.run([*swift, "-I", work, "-L", work, "-lSwiftUI", HERE / "Client.swift",
                    "-o", "client"], cwd=work, check=True)
    subprocess.run([work / "client"], env=dict(os.environ, LD_LIBRARY_PATH=str(work)), check=True)


def run(cache, runtime, sdk, src, thin, values, environment, font, numeric, base, animation, work):
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    arm = thin.read_bytes()
    require("ordinal 22", probe.macho.read(arm)["dylibs"][21]["name"], LIB)
    strong = {n for n, o, w in probe.chained(arm) if o == 22 and not w}
    group = set((HERE / "imports.txt").read_text().splitlines())
    require("Color", (len(group), len(group & strong), len(strong)), (31, 31, 654))
    work.mkdir()
    native(work, values, environment)

    darling = src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    frameworks = darling / "System/Library/Frameworks"
    headers = frameworks / "AppKit.framework/Headers"
    res = runtime / "res"
    lib = runtime / "install/lib/swift"
    obj = work / "Both.o"
    subprocess.run([
        cache / "tc/usr/bin/swiftc", "-frontend", "-swift-version", "6", "-target",
        "arm64-apple-macosx27.0", "-resource-dir", res, "-sdk", darling,
        "-disable-readonly-static-objects", "-module-cache-path", "cache",
        "-disable-implicit-string-processing-module-import", "-parse-as-library",
        "-enable-library-evolution", "-O", "-module-name", "SwiftUI", "-I", numeric,
        "-Xcc", f"-F{frameworks}", "-Xcc", f"-F{frameworks}/CoreServices.framework/Frameworks",
        "-Xcc", "-fno-implicit-module-maps", "-Xcc", "-DTARGET_OS_WASI=0",
        "-Xcc", f"-fmodule-map-file={res}/shims/module.modulemap",
        "-Xcc", f"-fmodule-map-file={HERE}/module.modulemap",
        "-Xcc", f"-fmodule-map-file={font}/module.modulemap",
        "-emit-loaded-module-trace-path", "trace.json", "-emit-object",
        COLOR, font / "Font.swift", values, environment, "-o", obj.name],
        cwd=work, check=True, env=dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs")))
    trace = json.loads((work / "trace.json").read_text())
    expected = {(lib / f"{m}.swiftmodule/arm64-apple-macos.swiftmodule").resolve()
                for m in ("Swift", "_Concurrency")}
    require("modules", {Path(p).resolve() for p in trace["swiftmodules"]},
            expected | {numeric / "CoreGraphics.swiftmodule"})

    ids = [CORE, OBJC, SYSTEM, CG, APP, FD, CF, CONCURRENCY, CT]
    paths = [lib / "libswiftCore.dylib", sdk / OBJC[1:], sdk / SYSTEM[1:],
             numeric / Path(CG).name, sdk / APP[1:], sdk / FD[1:], sdk / CF[1:],
             lib / Path(CONCURRENCY).name, sdk / CT[1:]]
    for name, path in zip(ids, paths):
        meta = probe.macho.read(path.read_bytes())
        require(name, (meta["id"], meta["subtype"], meta["filetype"]), (name, "arm64", "dylib"))
        if (meta.get("signature") or {}).get("kind") not in ("adhoc", "linker-signed"):
            raise ValueError(f"unsigned provider {name}")

    objects = [obj, animation / "Animation.o",
               *(base / f"{name}.o" for name in ("Shortcuts", "BindingState", "Constants", "Values"))]
    api = work / "exports"
    names = set(output("llvm-nm", "-gjU", obj)) & strong
    require("Color object", names & group, group)
    for other in objects[1:]:
        names.update(set(output("llvm-nm", "-gjU", other)) & strong)
    write_names(api, names)
    require("combined demand", digest(api), "c3b63894ac311350cfbbf455f8480863a34f1e926ae12a61b1bbde17ec856bb9")
    image = work / "SwiftUI"
    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
          "-syslibroot", sdk, "-Z", "-ignore_auto_link", "-no_uuid", "-fixup_chains",
          "-adhoc_codesign", "-undefined", "error", "--error-limit=0", "-dylib",
          "-compatibility_version", "1", "-current_version", "1", "-install_name", LIB,
          "-exported_symbols_list", api, *objects]
    subprocess.run([*ld, *paths, "-o", image], check=True)
    data = image.read_bytes()
    meta = probe.macho.read(data)
    require("image", (meta["id"], meta["subtype"], meta["filetype"], meta["fixups"],
                      meta["signature"]["kind"]), (LIB, "arm64", "dylib", "chained", "linker-signed"))
    require("loads", [(d["name"], d["kind"]) for d in meta["dylibs"]], [(n, "load") for n in ids])
    require("exports", exports(image), names)
    bindings = probe.chained(data)
    require("providers", Counter((o, w) for _, o, w in bindings),
            {(i, False): n for i, n in enumerate([116, 8, 12, 1, 5, 0, 1, 5, 2], 1) if n})
    rows = [s.split() for s in output("llvm-objdump", "--macho", "--dyld-info", image)
            if s.startswith("__")]
    require("fixups", Counter(r[4] for r in rows), {"bind": 182, "rebase": 523})
    require("bound names", {r[-1] for r in rows if r[4] == "bind"}, {n for n, _, _ in bindings})
    required = {"_OBJC_CLASS_$_NSColor", "_OBJC_CLASS_$_NSAppearance", "_NSDeviceRGBColorSpace",
                "_NSAppearanceNameAqua", "_NSAppearanceNameDarkAqua"}
    appkit = sdk / APP[1:]
    require("AppKit", {n for n, o, _ in bindings if o == 5}, required)
    require("AppKit definitions", required - exports(appkit), set())
    methods = {row.split(" t ", 1)[1] for row in output("llvm-nm", appkit) if " t " in row}
    expected_methods = {
        "+[NSColor colorWithName:dynamicProvider:]",
        "+[NSColor colorWithSRGBRed:green:blue:alpha:]",
        "+[NSAppearance appearanceNamed:]",
        "-[NSAppearance performAsCurrentDrawingAppearance:]",
        "-[NSAppearance bestMatchFromAppearancesWithNames:]",
        "-[NSColor colorUsingColorSpaceName:]",
        "-[NSColor_CGColor colorUsingColorSpaceName:device:]",
        "-[NSColor_CGColor getRed:green:blue:alpha:]",
        "-[NSColor_CGColor colorWithAlphaComponent:]",
    }
    require("missing AppKit methods", expected_methods - methods, set())
    omit([*ld, *(p for p in paths if p != appkit)], work / "without-AppKit", required)
    inputs = [thin, *paths, *objects, values, environment, font / "Font.swift", COLOR,
              headers / "NSColor.h", headers / "NSAppearance.h"]
    (work / "inputs.json").write_text(json.dumps({p.name: digest(p) for p in inputs}, indent=2) + "\n")
    (work / "bindings.json").write_text(json.dumps(bindings, indent=2) + "\n")
    write_names(work / "remaining", strong - names)
    print("PASS", digest(image), len(names), "exports,", len(bindings), "imports,",
          Counter(r[4] for r in rows))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "runtime", "sdk", "src", "thin", "values", "environment",
                "font", "numeric", "base", "animation", "work"):
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    run(**vars(parser.parse_args()))
