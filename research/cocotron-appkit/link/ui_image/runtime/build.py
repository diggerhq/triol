# SPDX-License-Identifier: Apache-2.0
import os
import subprocess
from pathlib import Path

from link.ui_draw import check as draw
from link.ui_image import check as image

HERE = Path(__file__).resolve().parent


def build(a, headers, raster, pins, paths):
    out = a.work
    swift = a.cache / "tc/usr/bin/swiftc"
    res = a.runtime / "res"
    frameworks = headers / "System/Library/Frameworks"
    modules = [HERE, HERE.parent / "presentation", raster]
    extra = [
        "-I",
        out,
        *[
            arg
            for directory in modules
            for arg in ["-Xcc", f"-fmodule-map-file={directory}/module.modulemap"]
        ],
    ]
    flags = [
        swift,
        "-frontend",
        "-swift-version",
        "6",
        "-target",
        draw.TARGET,
        "-sdk",
        headers,
        "-resource-dir",
        res,
        "-disable-readonly-static-objects",
        "-module-cache-path",
        out / "cache",
        "-disable-implicit-string-processing-module-import",
        "-parse-as-library",
        "-enable-library-evolution",
        "-O",
        "-Xcc",
        f"-F{frameworks}",
        "-Xcc",
        f"-F{frameworks}/CoreServices.framework/Frameworks",
        "-Xcc",
        "-fno-implicit-module-maps",
        "-Xcc",
        "-DTARGET_OS_WASI=0",
        "-Xcc",
        f"-fmodule-map-file={res}/shims/module.modulemap",
        "-Xcc",
        f"-fmodule-map-file={draw.HERE}/module.modulemap",
        *extra,
    ]

    def run(*cmd):
        subprocess.run(
            cmd,
            cwd=out,
            env=dict(os.environ, LD_LIBRARY_PATH=str(a.cache / "hostlibs")),
            check=True,
        )

    sources = [
        HERE / "Label.swift",
        HERE.parent / "GlyphLine.swift",
        HERE.parents[1] / "ui_localized/Key.swift",
    ]
    for mode, file in [
        ("-emit-module", "SwiftUI.swiftmodule"),
        ("-emit-object", "Label.o"),
    ]:
        run(*flags, "-module-name", "SwiftUI", mode, *sources, "-o", file)
    lib = image.button.prior.LIB
    provider = out / "SwiftUI"
    deps = [
        draw.CORE,
        draw.OBJC,
        draw.SYSTEM,
        draw.CF,
        draw.APP,
        image.button.prior.FD,
        image.CG,
        image.FT,
    ]
    ld = [
        "ld64.lld",
        "-arch",
        "arm64",
        "-platform_version",
        "macos",
        "27",
        "27",
        "-syslibroot",
        a.sdk,
        "-Z",
        "-ignore_auto_link",
        "-no_uuid",
        "-fixup_chains",
        "-adhoc_codesign",
        "-undefined",
        "error",
        "--error-limit=0",
    ]
    run(
        *ld,
        "-dylib",
        "-install_name",
        lib,
        "-compatibility_version",
        "1",
        "-current_version",
        "1",
        "Label.o",
        "raster.o",
        "Present.o",
        *[paths[n] for n in deps],
        "-o",
        provider,
    )
    draw.require(
        "typed runtime",
        draw.digest(provider),
        "0b9e1377ae6e9eec58d89e0b681c87696281c97dc6b65e7115d0958d3ad5b75f",
    )
    hosting = HERE.parent / "hosting"
    run(
        *flags,
        "-module-name",
        "HostingClient",
        "-emit-object",
        hosting / "Client.swift",
        "-o",
        "Client.o",
    )
    run(
        *ld,
        "-pagezero_size",
        "0x4000",
        "Client.o",
        provider,
        *[paths[n] for n in deps[:3]],
        "-o",
        "Client",
    )
    expected = set((hosting / "imports.txt").read_text().splitlines())
    draw.require(
        "client demand",
        {
            n
            for n, o, w in draw.probe.chained((out / "Client").read_bytes())
            if o == 1 and not w
        },
        expected,
    )
    draw.require(
        "signed providers",
        [d["name"] for d in draw.probe.macho.read(provider.read_bytes())["dylibs"]],
        deps,
    )
    draw.clients(
        a,
        paths,
        Path(paths[draw.APP]),
        sources=[HERE / "Scene.swift"],
        flags_extra=extra,
        link_extra=[provider],
    )
    pins[lib] = {"s1": "0x110000000", "s2": "0x733400000"}
    paths[lib] = str(provider)
