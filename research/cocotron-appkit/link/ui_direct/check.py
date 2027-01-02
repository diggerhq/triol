# SPDX-License-Identifier: Apache-2.0
"""Opt-in direct SwiftUI value ABI. Leave the historical experiments intact."""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

LINK = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(LINK.parent))
from link.appkit import exports
from link.check import digest, output, probe
from link.shortcuts.check import CORE, LIB
from link.strict import CF, CT, FD, OBJC, SYSTEM

require = probe.require_equal
GROUPS = ("animation", "font", "color", "gradient", "text")


def freeze(source, work):
    # Only expose the immutable reference type to the compiler. Its
    # implementation remains internal and the stored reference stays private.
    name = source.stem
    require(name, digest(source), {
        "Animation": "b27729f3f4e5f7b19c8530e2964fb89fa02460b4667232e15499c362491a61b2",
        "Font": "eee981004d85fe9e12b43c3bd8d704cac33441f9fd1f2da57b8309ccca214033",
        "Color": "05bdf886647df773aa546be419f8add7341e3e172a45957aa30e6c54989c7ce7",
    }[name])
    data = source.read_text()
    payload = "Curve" if name == "Animation" else "Source"
    storage = "Descriptor" if name == "Font" else "Storage"
    # Transaction has its own Storage. Restrict edits to the first struct.
    body, separator, rest = data.partition("\npublic struct Transaction:")
    edits = [(f"public struct {name}:", f"@frozen public struct {name}:"),
             (f"private enum {payload}", f"enum {payload}"),
             (f"private final class {storage}", f"@usableFromInline final class {storage}")]
    if name == "Font":
        edits.append(("public struct Weight:", "@frozen public struct Weight:"))
    for old, new in edits:
        require(old, body.count(old), 1)
        body = body.replace(old, new)
    dest = work / source.name
    dest.write_text(body + separator + rest)
    return dest


def native(work, numeric, sources, dirs):
    local = work / "linux"
    bundle = local / "Check.bundle"
    bundle.mkdir(parents=True)
    for file in dirs["text"].glob("*.strings"):
        shutil.copy(file, bundle)
    for name in ("CoreGraphics.swiftmodule", "libCoreGraphics.so"):
        (local / name).symlink_to(numeric / "linux" / name)
    swift = ["swiftc", "-swift-version", "6", "-I", local, "-L", local, "-lCoreGraphics"]
    subprocess.run([*swift, "-enable-library-evolution", "-emit-library", "-emit-module",
                    "-module-name", "SwiftUI", *sources, LINK / "binding_state/BindingState.swift",
                    "-o", "libSwiftUI.so"], cwd=local, check=True)
    for group, directory in dirs.items():
        flags = ["-parse-as-library"] if group == "animation" else []
        subprocess.run([*swift, *flags, "-lSwiftUI", directory / "Client.swift", "-o", group],
                       cwd=local, check=True)
        subprocess.run([local / group, *([bundle] if group == "text" else [])],
                       env=dict(os.environ, LD_LIBRARY_PATH=str(local)), check=True)


def signatures(path):
    return {line.split('@"')[1].split('"')[0]: line for line in path.read_text().splitlines()
            if line.startswith("define swiftcc ") and '@"$s7SwiftUI' in line}


def check_ir(before, after):
    old, new = signatures(before), signatures(after)
    for suffix in ("4FontV4bodyACvgZ", "4FontV5titleACvgZ", "5ColorV3redACvgZ",
                   "9AnimationV6linear8durationACSd_tFZ", "9AnimationV6spring8response15dampingFraction13blendDurationACSd_S2dtFZ"):
        symbol = "$s7SwiftUI" + suffix
        require("previous " + suffix, "sret(" in old[symbol], True)
        require(suffix, new[symbol].split('@"')[0].replace("noalias ", ""), "define swiftcc ptr ")
    require("optional animation", "sret(%swift.opaque) %0, i64 %1," in
            new["$s7SwiftUI13withAnimationyxAA0D0VSg_xyKXEtKlF"], True)
    require("optional system weight", "(double %0, i64 %1, i8 %2," in
            new["$s7SwiftUI4FontV6system4size6weight6designAC12CoreGraphics7CGFloatV_AC6WeightVSgAC6DesignOSgtFZ"], True)
    for weight in ("light", "medium", "regular", "semibold"):
        name = f"$s7SwiftUI4FontV6WeightV{len(weight)}{weight}AEvgZ"
        require(weight, "double @" in new[name], True)
    for method, args in {
        "4fontyAcA4FontVSgF": "i64 %0, i64 %1, i64 %2, i8 %3, ptr %4",
        "15foregroundColoryAcA0E0VSgF": "i64 %0, i64 %1, i64 %2, i8 %3, ptr %4",
        "10fontWeightyAcA4FontV0E0VSgF": "i64 %0, i8 %1, i64 %2, i64 %3, i8 %4, ptr %5",
    }.items():
        symbol = "$s7SwiftUI4TextV" + method
        require("previous " + method, '"(ptr ' in old[symbol], True)
        require(method, new[symbol].split(" #")[0],
                'define swiftcc { i64, i64, i8, ptr } @"' + symbol + '"(' + args + ')')


def run(cache, runtime, sdk, src, thin, key, values, environment, numeric, base, prior, work, **dirs):
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    api = prior / "Text.exports"
    require("names", digest(api), "ae8669037dbe987c9b2ed5f0eeb74ca4e5b7ce5577655271f7c24726f35c2ca5")
    names = set(api.read_text().splitlines())
    strong = {n for n, o, w in probe.chained(thin.read_bytes()) if o == 22 and not w}
    require("demand", (len(strong), len(names & strong)), (654, 245))
    inputs = json.loads((prior / "inputs.json").read_text())
    lib = runtime / "install/lib/swift"
    ids = [CORE, OBJC, SYSTEM, "/usr/lib/swift/libswiftCoreGraphics.dylib",
           "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit", FD, CF,
           "/usr/lib/swift/libswift_Concurrency.dylib", CT]
    providers = [lib / Path(CORE).name, sdk / OBJC[1:], sdk / SYSTEM[1:],
                 numeric / Path(ids[3]).name, sdk / ids[4][1:], sdk / FD[1:], sdk / CF[1:],
                 lib / Path(ids[7]).name, sdk / CT[1:]]
    objects = [base / f"{name}.o" for name in ("Shortcuts", "BindingState", "Constants", "Values")]
    text = dirs["text"] / "Text.swift"
    gradient = dirs["gradient"] / "Gradient.swift"
    require("Gradient", digest(gradient), "1bbc15ada392ee2b06d3ee6df0c3a5527b6a13eb6954970b71c1e31b03f9024d")
    for path in [text, key, values, environment, *objects, *providers]:
        require(path.name, digest(path), inputs[path.name])
    work.mkdir()
    original = [dirs[g] / (g.title() + ".swift") for g in ("animation", "color", "font")]
    direct = [freeze(p, work) for p in original]
    shared = [text, gradient, key, values, environment]
    native(work, numeric, [*shared, *direct], dirs)

    darling = src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    frameworks = darling / "System/Library/Frameworks"
    res = runtime / "res"
    swift = [cache / "tc/usr/bin/swiftc", "-frontend", "-swift-version", "6", "-target",
             "arm64-apple-macosx27.0", "-resource-dir", res, "-sdk", darling,
             "-disable-readonly-static-objects", "-module-cache-path", "cache",
             "-disable-implicit-string-processing-module-import", "-parse-as-library",
             "-enable-library-evolution", "-O", "-module-name", "SwiftUI", "-I", numeric,
             "-Xcc", f"-F{frameworks}", "-Xcc", f"-F{frameworks}/CoreServices.framework/Frameworks",
             "-Xcc", "-fno-implicit-module-maps", "-Xcc", "-DTARGET_OS_WASI=0"]
    for directory in (res / "shims", dirs["color"], dirs["font"], dirs["animation"]):
        swift += ["-Xcc", f"-fmodule-map-file={directory}/module.modulemap"]
    env = dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs"))
    for files, out in [(original, "before.ll"), (direct, "after.ll")]:
        subprocess.run([*swift, "-emit-ir", *shared, *files, "-o", out], cwd=work, check=True, env=env)
    check_ir(work / "before.ll", work / "after.ll")
    obj = work / "Direct.o"
    subprocess.run([*swift, "-emit-loaded-module-trace-path", "trace.json", "-emit-object",
                    *shared, *direct, "-o", obj.name], cwd=work, env=env, check=True)
    loaded = json.loads((work / "trace.json").read_text())["swiftmodules"]
    expected = {(lib / f"{m}.swiftmodule/arm64-apple-macos.swiftmodule").resolve()
                for m in ("Swift", "_Concurrency")}
    require("modules", {Path(p).resolve() for p in loaded}, expected | {numeric / "CoreGraphics.swiftmodule"})
    image = work / "SwiftUI"
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
                    "-syslibroot", sdk, "-Z", "-ignore_auto_link", "-no_uuid", "-fixup_chains",
                    "-adhoc_codesign", "-undefined", "error", "--error-limit=0", "-dylib",
                    "-compatibility_version", "1", "-current_version", "1", "-install_name", LIB,
                    "-exported_symbols_list", api, obj, *objects, *providers, "-o", image], check=True)
    require("exports", exports(image), names)
    data = image.read_bytes()
    meta = probe.macho.read(data)
    require("image", (meta["id"], meta["subtype"], meta["filetype"], meta["fixups"],
                      meta["signature"]["kind"]), (LIB, "arm64", "dylib", "chained", "linker-signed"))
    require("loads", [(d["name"], d["kind"]) for d in meta["dylibs"]], [(n, "load") for n in ids])
    bindings = probe.chained(data)
    old = probe.chained((prior / "SwiftUI").read_bytes())
    require("binding delta", Counter(bindings), Counter([*old, ("_swift_setDeallocating", 1, False)]))
    require("positive strong imports", sum(o > 0 and not w for _, o, w in bindings), 236)
    rows = [s.split() for s in output("llvm-objdump", "--macho", "--dyld-info", image)
            if s.startswith("__")]
    require("fixups", Counter(r[4] for r in rows), {"bind": 279, "rebase": 678})
    require("bind names", {r[-1] for r in rows if r[4] == "bind"}, {n for n, _, _ in bindings})
    paths = [thin, *shared, *direct, obj, *objects, *providers]
    (work / "inputs.json").write_text(json.dumps({p.name: digest(p) for p in paths}, indent=2) + "\n")
    print("PASS", digest(image), "245 exports, 236 strong imports")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "runtime", "sdk", "src", "thin", "key", "values", "environment",
                "numeric", "base", "prior", "work"):
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    for group in GROUPS:
        parser.add_argument("--" + group, type=lambda p: Path(p).resolve(), default=LINK / ("ui_" + group))
    run(**vars(parser.parse_args()))
