# SPDX-License-Identifier: Apache-2.0
"""Host-only localized keys and Text on the signed gradient build."""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import shutil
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
TEXT = HERE / "Text.swift"


def native(work, numeric, sources):
    local = work / "linux"
    bundle = local / "Check.bundle"
    bundle.mkdir(parents=True)
    for file in HERE.glob("*.strings"):
        shutil.copy(file, bundle)
    for name in ("CoreGraphics.swiftmodule", "libCoreGraphics.so"):
        (local / name).symlink_to(numeric / "linux" / name)
    swift = ["swiftc", "-swift-version", "6", "-I", local, "-L", local, "-lCoreGraphics"]
    subprocess.run([*swift, "-enable-library-evolution", "-emit-library", "-emit-module",
                    "-module-name", "SwiftUI", TEXT, *sources, "-o", "libSwiftUI.so"],
                   cwd=local, check=True)
    subprocess.run([*swift, "-lSwiftUI", HERE / "Client.swift", "-o", "client"], cwd=local, check=True)
    subprocess.run([local / "client", bundle], env=dict(os.environ, LD_LIBRARY_PATH=str(local)), check=True)


def check_returns(ir, names):
    for name in names:
        if not name.endswith(("tcfC", "lufC", "F")):
            continue
        line, = [line for line in ir.splitlines() if line.startswith("define ") and
                 f'@"{name[1:]}"(' in line]
        require(name, line.split("@")[0], "define swiftcc { i64, i64, i8, ptr } ")
        if "tableName" in name:
            require("key registers", "(i64 %0, ptr %1, i1 %2, ptr %3," in line, True)


def run(cache, runtime, sdk, src, thin, key, values, environment, font, color, numeric,
        base, animation, prior, gradient, work):
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    require("Key.swift", digest(key), "7cee9a9e16230382f06f1c22cc22824d5032e540da5b419187fdb7f896728b5f")
    arm = thin.read_bytes()
    require("ordinal 22", probe.macho.read(arm)["dylibs"][21]["name"], LIB)
    strong = {n for n, o, w in probe.chained(arm) if o == 22 and not w}
    keys = {n for n in strong if n.startswith("_$s7SwiftUI18LocalizedStringKey") or "_FormatSpecifiable" in n}
    names = set((HERE / "imports.txt").read_text().splitlines())
    previous = exports(gradient / "SwiftUI")
    require("demand", (len(strong), len(previous), len(keys), len(names),
                       len((previous | keys | names) & strong)), (654, 220, 9, 16, 245))
    sources = [color / "Color.swift", font / "Font.swift", values, environment]
    objects = [gradient / "Gradient.o", prior / "Both.o", animation / "Animation.o",
               *(base / f"{name}.o" for name in ("Shortcuts", "BindingState", "Constants", "Values"))]
    lib = runtime / "install/lib/swift"
    ids = [CORE, OBJC, SYSTEM, "/usr/lib/swift/libswiftCoreGraphics.dylib",
           "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit", FD, CF,
           "/usr/lib/swift/libswift_Concurrency.dylib", CT]
    providers = [lib / Path(CORE).name, sdk / OBJC[1:], sdk / SYSTEM[1:],
                 numeric / Path(ids[3]).name, sdk / ids[4][1:], sdk / FD[1:], sdk / CF[1:],
                 lib / Path(ids[7]).name, sdk / CT[1:]]
    pins = json.loads((prior / "inputs.json").read_text())
    pins.update(json.loads((gradient / "inputs.json").read_text()))
    for path in [*objects, *sources, *providers]:
        require(path.name, digest(path), pins[path.name])
    work.mkdir()
    native(work, numeric, [key, *sources])

    darling = src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    frameworks = darling / "System/Library/Frameworks"
    res = runtime / "res"
    swift = [cache / "tc/usr/bin/swiftc", "-frontend", "-swift-version", "6", "-target",
             "arm64-apple-macosx27.0", "-resource-dir", res, "-disable-readonly-static-objects",
             "-module-cache-path", "cache", "-disable-implicit-string-processing-module-import",
             "-parse-as-library", "-enable-library-evolution", "-O", "-module-name", "SwiftUI",
             "-Xcc", f"-fmodule-map-file={res}/shims/module.modulemap"]
    env = dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs"))
    subprocess.run([*swift, "-sdk", runtime / "sysroot", "-emit-object", key, "-o", "Key.o"],
                   cwd=work, check=True, env=env)
    compile_text = [*swift, "-sdk", darling, "-I", numeric, "-Xcc", f"-F{frameworks}",
                    "-Xcc", f"-F{frameworks}/CoreServices.framework/Frameworks",
                    "-Xcc", "-fno-implicit-module-maps", "-Xcc", "-DTARGET_OS_WASI=0",
                    "-Xcc", f"-fmodule-map-file={color}/module.modulemap",
                    "-Xcc", f"-fmodule-map-file={font}/module.modulemap",
                    "-primary-file", TEXT, key, *sources]
    subprocess.run([*compile_text, "-emit-ir", "-o", "Text.ll"], cwd=work, env=env, check=True)
    check_returns((work / "Text.ll").read_text(), names)
    subprocess.run([*compile_text, "-emit-loaded-module-trace-path", "trace.json", "-emit-object",
                    "-o", "Text.o"], cwd=work, env=env, check=True)
    loaded = json.loads((work / "trace.json").read_text())["swiftmodules"]
    expected = {(lib / f"{m}.swiftmodule/arm64-apple-macos.swiftmodule").resolve()
                for m in ("Swift", "_Concurrency")}
    require("modules", {Path(p).resolve() for p in loaded}, expected | {numeric / "CoreGraphics.swiftmodule"})

    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
          "-syslibroot", sdk, "-Z", "-ignore_auto_link", "-no_uuid", "-fixup_chains",
          "-adhoc_codesign", "-undefined", "error", "--error-limit=0", "-dylib",
          "-compatibility_version", "1", "-current_version", "1", "-install_name", LIB,
          *objects, *providers]
    combined = previous.copy()
    for stem, group, count, sites in [("Key", keys, 224, (259, 611)), ("Text", names, 235, (284, 720))]:
        obj = work / (stem + ".o")
        require(stem, set(output("llvm-nm", "-gjU", obj)) & strong, group)
        combined.update(group)
        api = work / (stem + ".exports")
        write_names(api, combined)
        flags = ["-exported_symbols_list", api]
        omit([*ld, *flags], work / ("without-" + stem), group)
        ld.append(obj)
        image = work / ("SwiftUI" if stem == "Text" else "with-keys")
        subprocess.run([*ld, *flags, "-o", image], check=True)
        require("exports", exports(image), combined)
        data = image.read_bytes()
        meta = probe.macho.read(data)
        require("image", (meta["id"], meta["subtype"], meta["filetype"], meta["fixups"],
                          meta["signature"]["kind"]), (LIB, "arm64", "dylib", "chained", "linker-signed"))
        require("loads", [(d["name"], d["kind"]) for d in meta["dylibs"]], [(n, "load") for n in ids])
        bindings = probe.chained(data)
        require("positive strong imports", (len(bindings), sum(o > 0 and not w for _, o, w in bindings)),
                (count, count))
        rows = [s.split() for s in output("llvm-objdump", "--macho", "--dyld-info", image)
                if s.startswith("__")]
        require("fixups", Counter(r[4] for r in rows), {"bind": sites[0], "rebase": sites[1]})
        require("bound names", {r[-1] for r in rows if r[4] == "bind"}, {n for n, _, _ in bindings})
        print(stem, digest(image), len(combined), "exports,", count, "strong imports")
    require("Foundation", {n for n, o, _ in bindings if o == 6},
            {"_OBJC_CLASS_$_NSBundle", "_OBJC_CLASS_$_NSString"})
    methods = {s.split(" t ", 1)[1] for s in output("llvm-nm", sdk / FD[1:]) if " t " in s}
    require("missing methods", {"+[NSBundle mainBundle]", "-[NSBundle localizedStringForKey:value:table:]",
            "-[NSPlaceholderString initWithBytes:length:encoding:]",
            "-[NSString(NSStringExtensionMethods) dataUsingEncoding:]"} - methods, set())
    write_names(work / "remaining", strong - combined)
    inputs = [*objects, *providers, *sources, TEXT, key, work / "Key.o", work / "Text.o"]
    (work / "inputs.json").write_text(json.dumps({p.name: digest(p) for p in inputs}, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("cache", "runtime", "sdk", "src", "thin", "key", "values", "environment",
                "font", "color", "numeric", "base", "animation", "prior", "gradient", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    run(**vars(parser.parse_args()))
