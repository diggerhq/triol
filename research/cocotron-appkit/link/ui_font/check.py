# SPDX-License-Identifier: Apache-2.0
"""Check the native Font client and link two partial ARM64 images for host inspection."""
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
from link.strict import OBJC, SYSTEM

require = probe.require_equal
GRAPHICS = "/usr/lib/swift/libswiftCoreGraphics.dylib"
TEXT = "/System/Library/Frameworks/CoreText.framework/Versions/A/CoreText"
API = HERE / "imports.txt"


def native(work, cg, sources):
    local = work / "linux"
    local.mkdir()
    swift = ["swiftc", "-swift-version", "6", "-I", local, "-L", local]
    library = [*swift, "-enable-library-evolution", "-emit-library", "-emit-module", "-module-name"]
    subprocess.run([*library, "CoreGraphics", cg, "-o", "libCoreGraphics.so"], cwd=local, check=True)
    subprocess.run([*library, "SwiftUI", "-lCoreGraphics", *sources, "-o", "libSwiftUI.so"],
                   cwd=local, check=True)
    subprocess.run([*swift, "-lCoreGraphics", "-lSwiftUI", HERE / "Client.swift", "-o", "client"],
                   cwd=local, check=True)
    subprocess.run([local / "client"], env=dict(os.environ, LD_LIBRARY_PATH=str(local)), check=True)


def inspect(image, name, loads, counts):
    data = image.read_bytes()
    info = probe.macho.read(data)
    require("image", (info["id"], info["subtype"], info["filetype"], info["fixups"],
                      info["signature"]["kind"]), (name, "arm64", "dylib", "chained", "linker-signed"))
    require("loads", [(d["name"], d["kind"]) for d in info["dylibs"]], [(n, "load") for n in loads])
    bindings = probe.chained(data)
    require("strong ordinals", Counter((o, w) for _, o, w in bindings),
            {(i, False): count for i, count in enumerate(counts, 1) if count})
    (image.parent / (image.name + ".json")).write_text(json.dumps(bindings, indent=2) + "\n")
    return bindings


def run(cache, runtime, sdk, src, thin, values, environment, work):
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    arm = thin.read_bytes()
    require("ordinal 22", probe.macho.read(arm)["dylibs"][21]["name"], LIB)
    strong = {n for n, o, w in probe.chained(arm) if o == 22 and not w}
    names = {n for n in strong if n.startswith(("_$s7SwiftUI4FontV", "_$s7SwiftUI17EnvironmentValuesV4font"))}
    require("font demand", (len(strong), len(names)), (654, 27))
    require("manifest", set(API.read_text().splitlines()), names)

    darling = src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    frameworks = darling / "System/Library/Frameworks"
    original = src / "darling-corefoundation/submodules/swift-corelibs-foundation/Sources/Foundation/CGFloat.swift"
    header = frameworks / "CoreText.framework/Headers/CTFont.h"
    require("CTFont", digest(header), "a02a7103e8096ad85fa3c1b6a22673780224d8a116452e0054828c56dad485a8")
    require("CGFloat", digest(original), "1018bce7cfb0b0a9c6d5526256beda571dc0f8005810ba35f9a26719c06eb23b")
    work.mkdir()
    cg = work / "CGFloat.swift"
    # Keep the complete numeric type through Strideable. Omit standalone math overloads.
    cg.write_bytes(b"".join(original.read_bytes().splitlines(keepends=True)[:642]))
    sources = [HERE / "Font.swift", values, environment]
    native(work, cg, sources)

    res = runtime / "res"
    lib = runtime / "install/lib/swift"
    swift = [cache / "tc/usr/bin/swiftc", "-frontend", "-swift-version", "6", "-target",
             "arm64-apple-macosx27.0", "-resource-dir", res, "-Xcc",
             f"-fmodule-map-file={res}/shims/module.modulemap", "-disable-readonly-static-objects",
             "-module-cache-path", "cache", "-disable-implicit-string-processing-module-import",
             "-parse-as-library", "-enable-library-evolution"]
    env = dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs"))
    graphics = [*swift, "-module-name", "CoreGraphics", "-sdk", runtime / "sysroot"]
    for flags, dest in [(["-O", "-emit-module"], "CoreGraphics.swiftmodule"), (["-O", "-emit-object"], "CGFloat.o")]:
        subprocess.run([*graphics, *flags, cg, "-o", dest], check=True, env=env, cwd=work)
    subprocess.run([*swift, "-module-name", "SwiftUI", "-sdk", darling, "-I", work,
                    "-Xcc", f"-F{frameworks}", "-Xcc", "-fno-implicit-module-maps",
                    "-Xcc", f"-fmodule-map-file={HERE}/module.modulemap", "-Xcc", "-DTARGET_OS_WASI=0",
                    "-emit-loaded-module-trace-path", "trace.json", "-O", "-emit-object",
                    *sources, "-o", "Fonts.o"], cwd=work, check=True, env=env)
    trace = json.loads((work / "trace.json").read_text())
    expected = {(lib / f"{m}.swiftmodule/arm64-apple-macos.swiftmodule").resolve()
                for m in ("Swift", "_Concurrency")}
    require("Swift modules", {Path(p).resolve() for p in trace["swiftmodules"]},
            expected | {work / "CoreGraphics.swiftmodule"})

    providers = [lib / "libswiftCore.dylib", sdk / OBJC[1:], sdk / SYSTEM[1:]]
    ids = [CORE, OBJC, SYSTEM]
    ct = sdk / TEXT[1:]
    for path, name in zip([*providers, ct], [*ids, TEXT]):
        meta = probe.macho.read(path.read_bytes())
        require(name, (meta["id"], meta["subtype"], meta["filetype"]), (name, "arm64", "dylib"))
        if (meta.get("signature") or {}).get("kind") not in ("adhoc", "linker-signed"):
            raise ValueError(f"unsigned provider {name}")
    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
          "-syslibroot", sdk, "-Z", "-ignore_auto_link", "-no_uuid", "-fixup_chains",
          "-adhoc_codesign", "-undefined", "error", "--error-limit=0", "-dylib",
          "-compatibility_version", "1", "-current_version", "1", *providers, "-install_name"]
    overlay = work / Path(GRAPHICS).name
    subprocess.run([*ld, GRAPHICS, work / "CGFloat.o", "-o", overlay], check=True)
    inspect(overlay, GRAPHICS, ids, [154, 0, 2])
    image = work / "SwiftUI"
    command = [*ld, LIB, work / "Fonts.o", "-exported_symbols_list", API]
    subprocess.run([*command, overlay, ct, "-o", image], check=True)
    bindings = inspect(image, LIB, [*ids, GRAPHICS, TEXT], [107, 4, 4, 1, 2])
    require("exports", exports(image), names)
    rows = [s.split() for s in output("llvm-objdump", "--macho", "--dyld-info", image)
            if s.startswith("__")]
    require("fixups", Counter(r[4] for r in rows), {"bind": 123, "rebase": 317})
    require("bind names", {r[-1] for r in rows if r[4] == "bind"}, {n for n, _, _ in bindings})
    for i, provider, symbols in [(4, overlay, {"_$s12CoreGraphics7CGFloatVMn"}),
                                 (5, ct, {"_CTFontGetSymbolicTraits", "_CTFontGetSize"})]:
        require(provider.name, {n for n, o, _ in bindings if o == i}, symbols)
        require("missing definitions", symbols - exports(provider), set())
        dest = work / ("without-" + provider.name)
        result = subprocess.run([*command, ct if i == 4 else overlay, "-o", dest],
                                capture_output=True, text=True)
        errors = [s for s in result.stderr.splitlines() if "error:" in s]
        if not result.returncode or dest.exists() or any("undefined symbol: " not in s for s in errors):
            raise ValueError(result.stderr)
        require(dest.name, {s.split("undefined symbol: ")[1] for s in errors}, symbols)
    inputs = [thin, original, header, *sources, *providers, ct, overlay, work / "Fonts.o"]
    (work / "inputs.json").write_text(json.dumps({p.name: digest(p) for p in inputs}, indent=2) + "\n")
    print("PASS", digest(image), len(names), "exports,", len(bindings), "strong imports")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "runtime", "sdk", "src", "thin", "values", "environment", "work"):
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    run(**vars(parser.parse_args()))
