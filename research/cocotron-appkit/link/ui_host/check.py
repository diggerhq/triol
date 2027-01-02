# SPDX-License-Identifier: Apache-2.0
"""Host-only replay of the environment store and generic AppKit host."""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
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


def native(a, sources, headers):
    local = a.work / "linux"
    local.mkdir()
    flags = ["swiftc", "-swift-version", "6", "-I", local, "-L", local, "-I", headers]
    paths = [a.numeric / "linux", a.observation / "linux"]
    for path in paths:
        flags.extend(["-I", path, "-L", path])
    flags.extend(["-lCoreGraphics", "-lCombine"])
    subprocess.run([*flags, "-enable-library-evolution", "-emit-library", "-emit-module",
                    "-module-name", "SwiftUI", *sources, "-o", "libSwiftUI.so"], cwd=local, check=True)
    subprocess.run([*flags, "-lSwiftUI", HERE / "Client.swift", "-o", "client"],
                   cwd=local, check=True)
    search = os.pathsep.join(map(str, [local, *paths]))
    subprocess.run([local / "client"], env=dict(os.environ, LD_LIBRARY_PATH=search), check=True)


def compile_host(a, sources, headers):
    sdk = a.src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    res = a.runtime / "res"
    frameworks = sdk / "System/Library/Frameworks"
    swift = [a.cache / "tc/usr/bin/swiftc", "-frontend", "-swift-version", "6", "-target",
             "arm64-apple-macosx27.0", "-sdk", sdk, "-resource-dir", res,
             "-disable-readonly-static-objects", "-module-cache-path", a.work / "cache",
             "-disable-implicit-string-processing-module-import", "-parse-as-library",
             "-enable-library-evolution", "-O", "-I", a.numeric, "-I", a.observation, "-I", headers,
             "-Xcc", f"-F{frameworks}", "-Xcc", f"-F{frameworks}/CoreServices.framework/Frameworks",
             "-Xcc", "-fno-implicit-module-maps", "-Xcc", "-DTARGET_OS_WASI=0"]
    for path in (res / "shims", a.color, a.font, LINK / "ui_animation", HERE):
        swift.extend(["-Xcc", f"-fmodule-map-file={path}/module.modulemap"])
    swift.extend(["-module-name", "SwiftUI", "-primary-file", *sources])
    env = dict(os.environ, LD_LIBRARY_PATH=str(a.cache / "hostlibs"))
    obj = a.work / "Host.o"
    subprocess.run([*swift, "-emit-object", "-emit-loaded-module-trace-path", a.work / "trace.json",
                    "-o", obj], env=env, check=True)
    subprocess.run([*swift, "-emit-ir", "-o", a.work / "Host.ll"], env=env, check=True)
    ir = (a.work / "Host.ll").read_text()
    for shape in [
        'define swiftcc ptr @"$s7Combine16ObservableObjectP7SwiftUIE16environmentStore',
        'define swiftcc ptr @"$s7SwiftUI13NSHostingViewC04rootD0ACyxGx_tcfc"(ptr noalias %0, ptr swiftself %1)',
        'define swiftcc void @"$s7SwiftUI13NSHostingViewC04rootD0xvsTj"(ptr noalias %0, ptr swiftself %1)',
        'define swiftcc i64 @"$s7SwiftUI13NSHostingViewC5coder04rootD0ACyxGSgSo7NSCoderC_xtcfc"',
        'symbolic So6NSViewC', 'objc_msgSendSuper2', 'setNeedsDisplay:',
    ]:
        require(shape, shape in ir, True)
    loaded = json.loads((a.work / "trace.json").read_text())["swiftmodules"]
    expected = {(a.runtime / f"install/lib/swift/{m}.swiftmodule/arm64-apple-macos.swiftmodule").resolve()
                for m in ("Swift", "_Concurrency")}
    expected.update({a.numeric / "CoreGraphics.swiftmodule", a.observation / "Combine.swiftmodule"})
    require("Swift modules", {Path(p).resolve() for p in loaded}, expected)
    return obj


def run(a):
    require("Ghostty", digest(a.thin), probe.PIN["sha256"])
    arm = a.thin.read_bytes()
    require("ordinal 22", probe.macho.read(arm)["dylibs"][21]["name"], LIB)
    strong = {n for n, o, w in probe.chained(arm) if o == 22 and not w}
    weak = {n for n, o, w in probe.chained(arm) if o == 22 and w}
    group = set((HERE / "imports.txt").read_text().splitlines())
    coder = set((HERE / "weak.txt").read_text().splitlines())
    prior = exports(a.observation / "SwiftUI")
    names = prior | group | coder
    require("demand", (len(strong), len(prior), len(group & strong), len(coder & weak),
                       len(names & strong), len(names)), (654, 280, 5, 2, 285, 287))
    objects = [a.base / n for n in ("Shortcuts.o", "Constants.o", "Values.o")]
    combined = a.transaction / "Combined.o"
    observed = a.observation / "Objects.o"
    animation = a.transaction / "Animation.swift"
    sources = [HERE / "Host.swift", a.objects, a.text / "Text.swift", a.gradient / "Gradient.swift",
               a.key, LINK / "ui_values/Values.swift", LINK / "ui_environment/Environment.swift",
               animation, a.direct / "Color.swift", a.direct / "Font.swift", a.binding,
               LINK / "ui_view/View.swift", a.structure]
    pins = json.loads(a.pins.read_text())
    pins.update({
        "Combined.o": "3ce364010617b84ab96703a20754e86c8b2a44272758ca1cbfe3a1ef7829e2c6",
        "Objects.o": "61e75486ebbdac173ce6728b51e70ededfbb76e0a32d4f0721d0fee0f72bc9eb",
        "Objects.swift": "0aec1c9fd4f6872f9ab84d46f7d1dd7ea498e84763857ff9c5d5025b4be50a1a",
        "Animation.swift": "86973f31d50a1bb0d6f217167f73148064fd5c5364bf92727b686ff1f7466d0a",
        "Combine": "f31be07b035ec74b75fd5e3f4b6b8c20e3efeb9fb779ca0f567bf66250e640f3",
    })
    lib = a.runtime / "install/lib/swift"
    ids = [CORE, OBJC, SYSTEM, "/usr/lib/swift/libswiftCoreGraphics.dylib",
           "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit", FD, CF,
           "/usr/lib/swift/libswift_Concurrency.dylib", CT,
           "/System/Library/Frameworks/Combine.framework/Versions/A/Combine"]
    providers = [lib / Path(CORE).name, a.sdk / OBJC[1:], a.sdk / SYSTEM[1:],
                 a.numeric / Path(ids[3]).name, a.sdk / ids[4][1:], a.sdk / FD[1:], a.sdk / CF[1:],
                 lib / Path(ids[7]).name, a.sdk / CT[1:]]
    for path in [*objects, *providers, combined, observed, a.combine, *sources[1:]]:
        require(path.name, digest(path), pins[path.name])
    require("AppKit class", "_OBJC_CLASS_$_NSView" in exports(providers[4]), True)
    work = a.work
    work.mkdir()
    headers = a.observation / "COpenCombineHelpers/include"
    obj = compile_host(a, sources, headers)
    require("new names", set(output("llvm-nm", "-gjU", obj)) & (strong | weak), group | coder)
    api = work / "exports"
    write_names(api, names)
    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
          "-syslibroot", a.sdk, "-Z", "-ignore_auto_link", "-no_uuid", "-fixup_chains",
          "-adhoc_codesign", "-undefined", "error", "--error-limit=0", "-dylib",
          "-compatibility_version", "1", "-current_version", "1", "-install_name", LIB,
          *objects, *providers, combined, observed, a.combine, "-exported_symbols_list", api]
    image = work / "SwiftUI"
    subprocess.run([*ld, obj, "-o", image], check=True)
    omit(ld, work / "without-host", group | coder)
    require("exports", exports(image), names)
    data = image.read_bytes()
    meta = probe.macho.read(data)
    require("image", (meta["id"], meta["subtype"], meta["filetype"], meta["fixups"],
                      meta["signature"]["kind"]), (LIB, "arm64", "dylib", "chained", "linker-signed"))
    require("loads", [(d["name"], d["kind"]) for d in meta["dylibs"]], [(n, "load") for n in ids])
    bindings = probe.chained(data)
    require("imports", (len(bindings), all(o > 0 and not w for _, o, w in bindings)), (280, True))
    rows = [s.split() for s in output("llvm-objdump", "--macho", "--dyld-info", image) if s.startswith("__")]
    require("fixups", Counter(r[4] for r in rows), {"bind": 340, "rebase": 920})
    require("bind names", {r[-1] for r in rows if r[4] == "bind"}, {n for n, _, _ in bindings})
    write_names(work / "remaining", strong - names)
    native(a, sources, headers)
    print("PASS", digest(image), "285 strong, 2 weak, 369 strong remaining")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "runtime", "sdk", "src", "thin", "numeric", "base", "direct",
                "transaction", "observation", "combine", "key", "work"):
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    for key, name in dict(pins="transaction/pins.json", objects="observation/Objects.swift",
                          binding="binding_layout/BindingState.swift", structure="structure/Structure.swift",
                          font="font", color="color", text="text", gradient="gradient").items():
        parser.add_argument("--" + key, type=lambda p: Path(p).resolve(), default=LINK / ("ui_" + name))
    run(parser.parse_args())
