# SPDX-License-Identifier: Apache-2.0
"""Rebuild the combined SwiftUI experiment with an inline Transaction."""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
LINK = HERE.parent
sys.path.insert(0, str(LINK.parent))
from link.appkit import exports
from link.check import digest, output, probe
from link.shortcuts.check import CORE, LIB
from link.strict import CF, CT, FD, OBJC, SYSTEM
from link.swiftui_combined.sdk import omit, write_names

require = probe.require_equal


def freeze(original, dest):
    text = original.read_text()
    for old, new in [
        ("public struct Transaction:", "@frozen public struct Transaction:"),
        ("private final class Storage:", "@usableFromInline internal final class Storage:"),
    ]:
        require(old, text.count(old), 1)
        text = text.replace(old, new)
    dest.write_text(text)
    require("frozen source", digest(dest),
            "86973f31d50a1bb0d6f217167f73148064fd5c5364bf92727b686ff1f7466d0a")


def native(work, numeric, sources, clients, text):
    local = work / "linux"
    local.mkdir()
    bundle = local / "Check.bundle"
    bundle.mkdir()
    for p in text.glob("*.strings"):
        shutil.copy(p, bundle)
    for name in ("CoreGraphics.swiftmodule", "libCoreGraphics.so"):
        (local / name).symlink_to(numeric / "linux" / name)
    swift = ["swiftc", "-swift-version", "6", "-I", local, "-L", local, "-lCoreGraphics"]
    subprocess.run([*swift, "-enable-library-evolution", "-emit-library", "-emit-module",
                    "-module-name", "SwiftUI", *sources, "-o", "libSwiftUI.so"], cwd=local, check=True)
    for directory in clients:
        flags = ["-parse-as-library"] if directory == LINK / "ui_animation" else []
        exe = local / directory.name
        subprocess.run([*swift, "-lSwiftUI", *flags, directory / "Client.swift", "-o", exe],
                       cwd=local, check=True)
        subprocess.run([exe, bundle], cwd=local, check=True, env=dict(os.environ, LD_LIBRARY_PATH=str(local)))


def check_layout(ir, frozen):
    sizes = dict(transactionSize=8, stateSize=16, boolSize=17, boolStride=24, doubleSize=24, stringSize=32)
    for name, size in sizes.items():
        marker = f'@"$s6Layout{len(name)}{name}SiyF"()'
        body = ir.split(marker, 1)[1].split("\n}", 1)[0]
        result = body.splitlines()[-1].strip()
        if frozen or name == "stateSize":
            require(name, result, f"ret i64 {size}")
        else:
            require(name + " resilient", result.startswith("ret i64 %"), True)
    for name in ("5StateV14projectedValue", "7BindingV3get3set", "7BindingV8constant"):
        calls = [line for line in ir.splitlines() if "call swiftcc void" in line and name in line]
        require(name, (len(calls), "sret(%swift.opaque)" in "".join(calls)), (1, True))
    call = next(line for line in ir.splitlines() if "call swiftcc void" in line and "15withTransaction" in line)
    require("Transaction argument", call.split(", ")[1], "ptr %0" if frozen else "ptr noalias %0")


def check_offsets(obj):
    assembly = "\n".join(output("llvm-objdump", "-dr", obj))
    for name, base, reads in [
        ("5StateV14projectedValue", 8, ["ldp x0, x1, [sp, #0x8]", "ldrb w2, [sp, #0x18]"]),
        ("7BindingV3get3set", 8, ["ldp x0, x1, [sp, #0x8]", "ldr d0, [sp, #0x18]"]),
        ("7BindingV8constant", 16, ["ldp x0, x1, [sp, #0x10]", "ldp x2, x3, [sp, #0x20]"]),
    ]:
        before, after = re.split(r"ARM64_RELOC_BRANCH26\s+_\$s7SwiftUI" + name, assembly)
        require(name + " x8", f"add x8, sp, #{base:#x}" in " ".join(before.splitlines()[-6:]).replace("\t", " "), True)
        instructions = [" ".join(line.split()) for line in after.splitlines()[1:3]]
        require(name + " offsets", [s.endswith(r) for s, r in zip(instructions, reads)], [True, True])


def run(a):
    work = a.work
    require("Ghostty", digest(a.thin), probe.PIN["sha256"])
    arm = a.thin.read_bytes()
    require("ordinal 22", probe.macho.read(arm)["dylibs"][21]["name"], LIB)
    strong = {n for n, o, w in probe.chained(arm) if o == 22 and not w}
    group = set((LINK / "binding_state/imports.txt").read_text().splitlines())
    api = a.structure_output / "exports"
    names = set(api.read_text().splitlines())
    require("demand", (len(strong), len(names & strong), len(group & names)), (654, 273, 14))
    sources = [a.text / "Text.swift", a.gradient / "Gradient.swift", a.key,
               LINK / "ui_values/Values.swift", LINK / "ui_environment/Environment.swift",
               a.direct / "Animation.swift", a.direct / "Color.swift", a.direct / "Font.swift",
               a.binding / "BindingState.swift", a.view / "View.swift", a.structure / "Structure.swift"]
    objects = [a.base / n for n in ("Shortcuts.o", "Constants.o", "Values.o")]
    lib = a.runtime / "install/lib/swift"
    ids = [CORE, OBJC, SYSTEM, "/usr/lib/swift/libswiftCoreGraphics.dylib",
           "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit", FD, CF,
           "/usr/lib/swift/libswift_Concurrency.dylib", CT]
    providers = [lib / Path(CORE).name, a.sdk / OBJC[1:], a.sdk / SYSTEM[1:],
                 a.numeric / Path(ids[3]).name, a.sdk / ids[4][1:], a.sdk / FD[1:], a.sdk / CF[1:],
                 lib / Path(ids[7]).name, a.sdk / CT[1:]]
    require("inputs", {p.name: digest(p) for p in [*sources, *providers, *objects, api]},
            json.loads((HERE / "pins.json").read_text()))
    work.mkdir()
    sdk = a.src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    frameworks = sdk / "System/Library/Frameworks"
    res = a.runtime / "res"
    compiler = [
        a.cache / "tc/usr/bin/swiftc", "-frontend", "-swift-version", "6", "-target",
        "arm64-apple-macosx27.0", "-resource-dir", res, "-sdk", sdk,
        "-disable-readonly-static-objects", "-module-cache-path", work / "cache",
        "-disable-implicit-string-processing-module-import", "-parse-as-library",
        "-enable-library-evolution", "-O", "-I", a.numeric,
        "-Xcc", f"-F{frameworks}", "-Xcc", f"-F{frameworks}/CoreServices.framework/Frameworks",
        "-Xcc", "-fno-implicit-module-maps", "-Xcc", "-DTARGET_OS_WASI=0",
    ]
    for directory in (res / "shims", a.color, a.font, LINK / "ui_animation"):
        compiler.extend(["-Xcc", f"-fmodule-map-file={directory}/module.modulemap"])

    def compile_module(name, *args):
        subprocess.run([*compiler, "-module-name", name, *args], cwd=work, check=True,
                       env=dict(os.environ, LD_LIBRARY_PATH=str(a.cache / "hostlibs")))

    for frozen, directory in [(False, work / "resilient"), (True, work)]:
        if frozen:
            freeze(a.direct / "Animation.swift", work / "Animation.swift")
            sources[sources.index(a.direct / "Animation.swift")] = work / "Animation.swift"
        else:
            directory.mkdir()
        compile_module("SwiftUI", "-emit-module", *sources, "-o", directory / "SwiftUI.swiftmodule")
        compile_module("Layout", "-I", directory, "-emit-ir", HERE / "Layout.swift", "-o", directory / "Layout.ll")
        check_layout((directory / "Layout.ll").read_text(), frozen)
    compile_module("Layout", "-I", work, "-emit-object", HERE / "Layout.swift", "-o", "Layout.o")
    check_offsets(work / "Layout.o")
    obj = work / "Combined.o"
    compile_module("SwiftUI", "-emit-loaded-module-trace-path", "trace.json", "-emit-object",
                   *sources, "-o", obj)
    loaded = json.loads((work / "trace.json").read_text())["swiftmodules"]
    expected = {(lib / f"{m}.swiftmodule/arm64-apple-macos.swiftmodule").resolve()
                for m in ("Swift", "_Concurrency")}
    require("modules", {Path(p).resolve() for p in loaded}, expected | {a.numeric / "CoreGraphics.swiftmodule"})
    require("binding definitions", set(output("llvm-nm", "-gjU", obj)) & group, group)
    image = work / "SwiftUI"
    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
          "-syslibroot", a.sdk, "-Z", "-ignore_auto_link", "-no_uuid", "-fixup_chains",
          "-adhoc_codesign", "-undefined", "error", "--error-limit=0", "-dylib",
          "-compatibility_version", "1", "-current_version", "1", "-install_name", LIB,
          *objects, *providers, obj, "-exported_symbols_list", api]
    subprocess.run([*ld, "-o", image], check=True)
    require("exports", exports(image), names)
    data = image.read_bytes()
    meta = probe.macho.read(data)
    require("image", (meta["id"], meta["subtype"], meta["filetype"], meta["fixups"],
                      meta["signature"]["kind"]), (LIB, "arm64", "dylib", "chained", "linker-signed"))
    require("loads", [(d["name"], d["kind"]) for d in meta["dylibs"]], [(n, "load") for n in ids])
    bindings = probe.chained(data)
    require("imports", (len(bindings), all(o > 0 and not w for _, o, w in bindings)), (258, True))
    rows = [s.split() for s in output("llvm-objdump", "--macho", "--dyld-info", image) if s.startswith("__")]
    require("fixups", Counter(r[4] for r in rows), {"bind": 313, "rebase": 863})
    require("bind names", {r[-1] for r in rows if r[4] == "bind"}, {n for n, _, _ in bindings})
    negative = work / "without-concurrency"
    missing = {name for name, ordinal, _ in bindings if ordinal == 8}
    require("task-local imports", len(missing), 5)
    omit([p for p in ld if p != providers[7]], negative, missing)
    write_names(work / "remaining", strong - names)
    native(work, a.numeric, sources, [a.binding, LINK / "binding_state", LINK / "ui_animation",
           a.font, a.color, a.gradient, a.text, a.view, a.structure], a.text)
    print("PASS", digest(image), "273 exports, 258 strong imports, 381 remaining")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "runtime", "sdk", "src", "thin", "key", "numeric", "base",
                "direct", "structure_output", "work"):
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    for key in ("font", "color", "gradient", "text", "view", "structure", "binding"):
        default = "ui_binding_layout" if key == "binding" else "ui_" + key
        parser.add_argument("--" + key, type=lambda p: Path(p).resolve(), default=LINK / default)
    run(parser.parse_args())
