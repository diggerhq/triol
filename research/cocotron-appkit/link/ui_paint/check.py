# SPDX-License-Identifier: Apache-2.0
"""Replay #726, execute Linux pixel controls and strictly link an ARM64 drawing client."""

import argparse
import os
import subprocess
import sys
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.ui_modifier import check as layout
from link.ui_paint import pixels
from link.ui_representable import check as prior

require = layout.require


def host(work, base, numeric, include, lib, fonts):
    local = base / "linux"
    num = numeric / "linux"

    def run(*args):
        subprocess.run(args, cwd=work, check=True)

    run(
        "clang",
        "-fPIC",
        "-O2",
        "-Wall",
        "-Werror",
        "-I",
        include,
        "-c",
        HERE / "raster.c",
        "-o",
        "host.o",
    )
    flags = [
        "swiftc",
        "-swift-version",
        "6",
        "-I",
        HERE,
        "-I",
        work,
        "-I",
        local,
        "-I",
        num,
        "-L",
        local,
        "-L",
        num,
        "-L",
        work,
        "-lSwiftUI",
        "-lCoreGraphics",
    ]
    run(
        *flags,
        "-emit-library",
        "-emit-module",
        "-module-name",
        "LeafPaint",
        HERE / "Paint.swift",
        "host.o",
        "-L",
        lib,
        "-lfreetype",
        "-o",
        "libLeafPaint.so",
    )
    run(
        *flags, "-lLeafPaint", HERE / "Scene.swift", HERE / "main.swift", "-o", "client"
    )
    subprocess.run(
        [work / "client", fonts, work],
        cwd=work,
        check=True,
        env=dict(os.environ, LD_LIBRARY_PATH=f"{work}:{local}:{num}:{lib}"),
    )
    pixels.check(work)


def target(a, base):
    work = a.work
    sdk, swift, ld = prior.toolchain(a)

    def run(*args, check=False, **kw):
        return subprocess.run(
            args,
            cwd=work,
            env=dict(os.environ, LD_LIBRARY_PATH=str(a.cache / "hostlibs")),
            check=check,
            **kw,
        )

    flags = [
        *swift,
        "-I",
        a.observation,
        "-I",
        a.observation / "COpenCombineHelpers/include",
        "-I",
        base,
        "-Xcc",
        f"-fmodule-map-file={HERE}/module.modulemap",
    ]
    for mode, out in [
        ("-emit-object", "Paint.o"),
        ("-emit-module", "LeafPaint.swiftmodule"),
    ]:
        run(
            *flags,
            "-module-name",
            "LeafPaint",
            mode,
            HERE / "Paint.swift",
            "-o",
            out,
            check=True,
        )
    run(
        *flags,
        "-I",
        work,
        "-module-name",
        "Consumer",
        "-emit-object",
        HERE / "Scene.swift",
        HERE / "Client.swift",
        "-o",
        "Client.o",
        check=True,
    )
    for src in ["raster.c", "display.m"]:
        run(
            "clang",
            "-target",
            "arm64-apple-macos27",
            "-isysroot",
            sdk,
            f"-F{sdk}/System/Library/Frameworks/CoreServices.framework/Frameworks",
            "-I",
            a.ft_include,
            "-fblocks",
            "-DDARLING",
            "-O2",
            "-c",
            HERE / src,
            "-o",
            src + ".o",
            check=True,
        )
    client = set(layout.output("llvm-nm", "-uj", work / "Client.o"))
    require(
        "consumer",
        {
            "_$s7SwiftUI13NSHostingViewC04rootD0xvsTj",
            "_$s9LeafPaint0B4HostC8rootViewACyxGx_tcfc",
            "_$s9LeafPaint0B4HostC5facesAA5FacesVSgvs",
        }
        <= client,
        True,
    )
    meta = layout.probe.macho.read((base / "SwiftUI").read_bytes())
    ids = [d["name"] for d in meta["dylibs"]] + [
        "/usr/lib/libfreetype.6.dylib",
        "/System/Library/Frameworks/CoreGraphics.framework/Versions/A/CoreGraphics",
    ]
    providers = [a.sdk / n[1:] for n in ids]
    for i in (0, 7):
        providers[i] = a.runtime / "install/lib/swift" / Path(ids[i]).name
    providers[3] = a.numeric / Path(ids[3]).name
    providers[9] = a.combine
    require(
        "FreeType",
        layout.digest(providers[10]),
        "50eb8c5878b0497f71e3b9a7e4210da292a57abc9904cecedbd4cd63098b0c1f",
    )
    require(
        "CoreGraphics",
        layout.digest(providers[11]),
        "48ddc4b443623091e2ddd6abe971d70d11b0d831f688ba1542f9b4948e94c033",
    )
    start = [
        *ld,
        "-dylib",
        "-install_name",
        prior.LIB,
        "-compatibility_version",
        "1",
        "-current_version",
        "1",
        a.base / "Shortcuts.o",
        a.base / "Constants.o",
    ]
    end = [
        base / "Full.o",
        "Paint.o",
        "Client.o",
        "raster.c.o",
        "display.m.o",
        "-exported_symbols_list",
        base / "exports",
        "-o",
    ]
    run(*start, *providers, *end, "SwiftUI", check=True)
    image = work / "SwiftUI"
    require("exports", prior.exports(image), layout.read(base / "exports"))
    require(
        "drawRect thunk",
        "_$s9LeafPaint0B4HostC4drawyySo6CGRectVFTo"
        in layout.output("llvm-nm", "-j", image),
        True,
    )
    data = image.read_bytes()
    meta = layout.probe.macho.read(data)
    require(
        "image",
        (meta["id"], meta["subtype"], meta["fixups"], meta["signature"]["kind"]),
        (prior.LIB, "arm64", "chained", "linker-signed"),
    )
    require(
        "providers",
        [(d["name"], d["kind"]) for d in meta["dylibs"]],
        [(n, "load") for n in ids],
    )
    bindings = layout.probe.chained(data)
    require("strong", all(o > 0 and not w for _, o, w in bindings), True)
    ordinals = {n: o for n, o, _ in bindings}
    for symbol, ordinal in [
        ("_OBJC_CLASS_$_NSGraphicsContext", 5),
        ("_CFDataCreate", 7),
        ("_FT_Load_Glyph", 11),
        ("_CGContextDrawImage", 12),
    ]:
        require(symbol, ordinals[symbol], ordinal)
    rows = prior.rows(image)
    require("names", {r[-1] for r in rows if r[4] == "bind"}, set(ordinals))
    require(
        "counts",
        (len(bindings), Counter(r[4] for r in rows)),
        (318, {"bind": 391, "rebase": 1416}),
    )
    for i, symbol in [(10, "_FT_Load_Glyph"), (11, "_CGContextDrawImage")]:
        result = run(
            *start,
            *providers[:i],
            *providers[i + 1 :],
            *end,
            "omitted",
            capture_output=True,
            text=True,
        )
        (work / f"omit-{i}.log").write_text(result.stderr)
        require(
            "provider omission",
            result.returncode != 0 and symbol in result.stderr,
            True,
        )
    print("PASS ARM64 link and omissions", layout.digest(image))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in [
        "cache",
        "runtime",
        "src",
        "sdk",
        "thin",
        "numeric",
        "base",
        "direct",
        "transaction",
        "observation",
        "combine",
        "previous",
        "color",
        "host",
        "ft_include",
        "ft_lib",
        "fonts",
        "work",
    ]:
        parser.add_argument(name, type=lambda s: Path(s).resolve())
    options = parser.parse_args()
    options.work.mkdir()
    base = options.work / "layout"
    layout.build(argparse.Namespace(**(vars(options) | {"work": base})))
    host(
        options.work,
        base,
        options.numeric,
        options.ft_include,
        options.ft_lib,
        options.fonts,
    )
    target(options, base)
