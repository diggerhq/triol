# SPDX-License-Identifier: Apache-2.0
"""Host-only protocol dispatch and signed ARM64 View witness inspection."""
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
VIEW = HERE / "View.swift"


def native(work, numeric, sources):
    local = work / "linux"
    local.mkdir()
    for name in ("CoreGraphics.swiftmodule", "libCoreGraphics.so"):
        (local / name).symlink_to(numeric / "linux" / name)
    swift = ["swiftc", "-swift-version", "6", "-I", local, "-L", local, "-lCoreGraphics"]
    subprocess.run([*swift, "-enable-library-evolution", "-emit-library", "-emit-module",
                    "-module-name", "SwiftUI", VIEW, *sources, "-o", "libSwiftUI.so"],
                   cwd=local, check=True)
    subprocess.run([*swift, "-lSwiftUI", HERE / "Client.swift", "-o", "client"], cwd=local, check=True)
    subprocess.run([local / "client"], env=dict(os.environ, LD_LIBRARY_PATH=str(local)), check=True)


def fixups(image):
    return [s.split() for s in output("llvm-objdump", "--macho", "--dyld-info", image)
            if s.startswith("__")]


def witnesses(thin, image, rows, group):
    # Compare contiguous references to the six requirements. The protocol
    # descriptor itself need not immediately precede each reference block.
    refs = {int(r[2], 16): r[-1] for r in fixups(thin)
            if r[:2] == ["__DATA_CONST", "__const"] and r[4] == "bind" and r[-1] in group}
    symbols = {}
    for line in output("llvm-nm", "-n", image):
        fields = line.split(maxsplit=2)
        if len(fields) == 3:
            address, _, name = fields
            symbols[name] = int(address, 16)
    requirements = sorted((n for n in group if n.endswith(("Tn", "Tl", "Tq"))), key=symbols.get)
    start = symbols["_$s7SwiftUI4ViewMp"]
    require("descriptor offsets", [symbols[n] - start for n in requirements], list(range(36, 84, 8)))
    blocks = [tuple(refs.get(addr + i * 8) for i in range(6)) for addr, name in refs.items()
              if name.endswith("Tn")]
    require("pinned reference blocks", Counter(blocks), {tuple(requirements): 28})

    rebases = {int(r[2], 16): int(r[-1], 16) for r in rows if r[4] == "rebase"}
    methods = ("05_makeD04view", "05_makeD4List", "14_viewListCount", "4body4Body")
    tables = [n for n in group if n.endswith("WP")]
    require("tables", len(tables), 3)
    for table in tables:
        slots = [rebases[symbols[table] + i * 8] for i in range(7)]
        require(table + " conformance", slots[0], symbols[table[:-2] + "Mc"])
        prefix = table[3:].split("4View")[0] + "4View"
        require(table + " Body conformance", slots[1] - 1,
                next(v for k, v in symbols.items() if k.startswith("_associated conformance " + prefix)))
        require(table + " Body", slots[2] - 1, symbols["_symbolic _____ s5NeverO"])
        for slot, method in zip(slots[3:], methods):
            target, = [v for k, v in symbols.items() if k.startswith("_$s" + prefix)
                       and method in k and k.endswith("TW")]
            require(table + " " + method, slot, target)


def run(cache, runtime, sdk, src, thin, key, values, environment, numeric, base, prior,
        work, font, color, text):
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    arm = thin.read_bytes()
    require("ordinal 22", probe.macho.read(arm)["dylibs"][21]["name"], LIB)
    strong = {n for n, o, w in probe.chained(arm) if o == 22 and not w}
    group = set((HERE / "imports.txt").read_text().splitlines())
    names = exports(prior / "SwiftUI") | group
    require("demand", (len(strong), len(group), len(names & strong)), (654, 13, 258))
    sources = [text / "Text.swift", key, prior / "Color.swift", prior / "Font.swift", values, environment]
    lib = runtime / "install/lib/swift"
    ids = [CORE, OBJC, SYSTEM, "/usr/lib/swift/libswiftCoreGraphics.dylib",
           "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit", FD, CF,
           "/usr/lib/swift/libswift_Concurrency.dylib", CT]
    providers = [lib / Path(CORE).name, sdk / OBJC[1:], sdk / SYSTEM[1:],
                 numeric / Path(ids[3]).name, sdk / ids[4][1:], sdk / FD[1:], sdk / CF[1:],
                 lib / Path(ids[7]).name, sdk / CT[1:]]
    direct = prior / "Direct.o"
    objects = [base / f"{name}.o" for name in ("Shortcuts", "BindingState", "Constants", "Values")]
    pins = json.loads((prior / "inputs.json").read_text())
    for path in [*sources, direct, *objects, *providers]:
        require(path.name, digest(path), pins[path.name])
    work.mkdir()
    native(work, numeric, sources)
    api = work / "exports"
    write_names(api, names)
    require("combined names", digest(api), "e2677bf6312cb4acac16df4568b19f9e0d84c06b8531f849de1998e45ef76e5b")

    darling = src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    frameworks = darling / "System/Library/Frameworks"
    res = runtime / "res"
    obj = work / "View.o"
    subprocess.run([
        cache / "tc/usr/bin/swiftc", "-frontend", "-swift-version", "6", "-target",
        "arm64-apple-macosx27.0", "-resource-dir", res, "-sdk", darling,
        "-disable-readonly-static-objects", "-module-cache-path", "cache",
        "-disable-implicit-string-processing-module-import", "-parse-as-library",
        "-enable-library-evolution", "-O", "-module-name", "SwiftUI", "-I", numeric,
        "-Xcc", f"-F{frameworks}", "-Xcc", f"-F{frameworks}/CoreServices.framework/Frameworks",
        "-Xcc", "-fno-implicit-module-maps", "-Xcc", "-DTARGET_OS_WASI=0",
        "-Xcc", f"-fmodule-map-file={res}/shims/module.modulemap",
        "-Xcc", f"-fmodule-map-file={color}/module.modulemap",
        "-Xcc", f"-fmodule-map-file={font}/module.modulemap",
        "-emit-loaded-module-trace-path", "trace.json", "-emit-object",
        "-primary-file", VIEW, *sources, "-o", obj.name],
        cwd=work, check=True, env=dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs")))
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
          "-exported_symbols_list", api, direct]
    subprocess.run([*ld, obj, *objects, *providers, "-o", image], check=True)
    omit([*ld, *objects, *providers], work / "without-view", group)
    require("exports", exports(image), names)
    data = image.read_bytes()
    meta = probe.macho.read(data)
    require("image", (meta["id"], meta["subtype"], meta["filetype"], meta["fixups"],
                      meta["signature"]["kind"]), (LIB, "arm64", "dylib", "chained", "linker-signed"))
    require("loads", [(d["name"], d["kind"]) for d in meta["dylibs"]], [(n, "load") for n in ids])
    bindings = probe.chained(data)
    old = probe.chained((prior / "SwiftUI").read_bytes())
    require("binding delta", Counter(bindings), Counter([*old, ("_$ss5NeverOMn", 1, False),
            ("_swift_getAssociatedConformanceWitness", 1, False)]))
    require("positive strong imports", sum(o > 0 and not w for _, o, w in bindings), 238)
    rows = fixups(image)
    require("fixups", Counter(r[4] for r in rows), {"bind": 288, "rebase": 786})
    require("bind names", {r[-1] for r in rows if r[4] == "bind"}, {n for n, _, _ in bindings})
    witnesses(thin, image, rows, group)
    write_names(work / "remaining", strong - names)
    paths = [thin, *sources, VIEW, direct, obj, *objects, *providers]
    (work / "inputs.json").write_text(json.dumps({p.name: digest(p) for p in paths}, indent=2) + "\n")
    print("PASS", digest(image), "258 exports, 238 imports, 28 reference groups, three witness tables")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "runtime", "sdk", "src", "thin", "key", "values", "environment",
                "numeric", "base", "prior", "work"):
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    for group in ("color", "font", "text"):
        parser.add_argument("--" + group, type=lambda p: Path(p).resolve(), default=HERE.parent / ("ui_" + group))
    run(**vars(parser.parse_args()))
