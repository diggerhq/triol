# SPDX-License-Identifier: Apache-2.0
"""Strict arm64 overlay link and signed standalone replay."""

import os
import subprocess as s
from pathlib import Path
from types import SimpleNamespace

from link.appkit import exports
from link.cf_overlay.boot import replay
from link.strict import OBJC, SYSTEM
from link.ui_draw import check as draw


def check(
    paths,
    *,
    module,
    source,
    ordinal,
    count,
    main,
    main_source,
    sources,
    objc_imports=None,
):
    cache, runtime, src, sdk, layout, tstart, kernel, out, thin = (
        Path(p).resolve() for p in paths
    )
    out.mkdir()
    pins, files = draw.inputs(SimpleNamespace(layout=layout, runtime=runtime))
    res = runtime / "res"
    headers = (
        src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    )
    swift = [
        cache / "tc/usr/bin/swiftc",
        "-frontend",
        "-swift-version",
        "6",
        "-target",
        draw.TARGET,
        "-resource-dir",
        res,
        "-Xcc",
        f"-fmodule-map-file={res}/shims/module.modulemap",
        "-disable-readonly-static-objects",
        "-module-cache-path",
        out / "cache",
        "-disable-implicit-string-processing-module-import",
        "-parse-as-library",
        "-enable-library-evolution",
        "-O",
    ]

    def run(*cmd):
        s.run(
            cmd,
            cwd=out,
            check=True,
            env=dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs")),
        )

    ld = [
        "ld64.lld",
        "-arch",
        "arm64",
        "-platform_version",
        "macos",
        "27",
        "27",
        "-syslibroot",
        sdk,
        "-Z",
        "-ignore_auto_link",
        "-no_uuid",
        "-fixup_chains",
        "-adhoc_codesign",
        "-undefined",
        "error",
        "--error-limit=0",
    ]
    name = f"/usr/lib/swift/libswift{module}.dylib"
    require = draw.require
    require("Ghostty", draw.digest(thin), draw.probe.PIN["sha256"])
    data = thin.read_bytes()
    require("ordinal", draw.probe.macho.read(data)["dylibs"][ordinal - 1]["name"], name)
    rows = [(n, w) for n, o, w in draw.probe.chained(data) if o == ordinal]
    demand = {n for n, w in rows if not w}
    require("strong imports", (len(rows), len(demand)), (count, count))
    flags = [
        *swift,
        "-sdk",
        headers,
        "-Xcc",
        "-fno-implicit-module-maps",
        "-Xcc",
        f"-fmodule-map-file={source}/module.modulemap",
    ]
    inputs = sources(out)
    for mode, path in [
        ("-emit-module", f"{module}.swiftmodule"),
        ("-emit-object", "Overlay.o"),
    ]:
        run(*flags, "-module-name", module, mode, *inputs, "-o", path)
    provider = out / Path(name).name
    deps = [OBJC, draw.CORE, SYSTEM] if objc_imports else [draw.CORE, OBJC, SYSTEM]
    libs = [files[n] for n in deps]
    run(
        *ld,
        "-dylib",
        "-compatibility_version",
        "1",
        "-current_version",
        "1",
        "-install_name",
        name,
        "Overlay.o",
        *libs,
        "-o",
        provider,
    )
    run(
        *flags,
        "-module-name",
        "Probe",
        "-I",
        out,
        "-emit-object",
        source / "Probe.swift",
        "-o",
        "Probe.o",
    )
    run(
        cache / "tc/usr/bin/clang",
        "-target",
        draw.TARGET,
        "-isysroot",
        headers,
        "-O2",
        "-c",
        source / main_source,
        "-o",
        "main.o",
    )
    client = out / "client"
    cmd = [*ld, "-pagezero_size", "0x4000", "main.o", "Probe.o"]
    run(*cmd, provider, *libs, "-o", client)
    require("exports", exports(provider) & demand, demand)
    for path, loads in [(provider, deps), (client, [name, *deps])]:
        raw = path.read_bytes()
        info = draw.probe.macho.read(raw)
        require("signature", info["signature"]["kind"], "linker-signed")
        require(
            "loads",
            [(d["name"], d["kind"]) for d in info["dylibs"]],
            [(n, "load") for n in loads],
        )
        bindings = draw.probe.chained(raw)
        require(
            "strong", all(1 <= o <= len(loads) and not w for n, o, w in bindings), True
        )
        first = {n for n, o, w in bindings if o == 1}
        if path == provider:
            require("identity", info["id"], name)
            if objc_imports:
                require("libobjc", first, objc_imports)
        else:
            require("client", first, demand)
    failure = s.run(
        [*cmd, *libs, "-o", "missing"],
        check=False,
        cwd=out,
        text=True,
        capture_output=True,
    )
    require("failure", failure.returncode != 0, True)
    require(
        "omission",
        {
            line.split()[-1]
            for line in failure.stderr.splitlines()
            if "undefined symbol:" in line
        },
        demand,
    )
    print(
        f"PASS {count} {module} imports, exports, client and omission",
        draw.digest(provider),
    )
    pins[name] = {"s1": "0x118000000", "s2": "0x73b400000"}
    files[name] = str(provider)
    replay(tstart, kernel, out, main, client, pins, files)
