# SPDX-License-Identifier: Apache-2.0
"""Build the arm64 Darwin signal overlay and run a standalone client."""

import os
import subprocess as s
import sys
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.appkit import exports
from link.cf_overlay.boot import replay
from link.strict import OBJC, SYSTEM
from link.ui_draw import check as draw

cache, runtime, src, sdk, layout, tstart, kernel, out, thin = (
    Path(p).resolve() for p in sys.argv[1:]
)
out.mkdir()
pins, files = draw.inputs(SimpleNamespace(layout=layout, runtime=runtime))
res = runtime / "res"
headers = src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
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
source = HERE / "darwin"
name = "/usr/lib/swift/libswiftDarwin.dylib"
getter = "_$s6Darwin7SIG_IGNyys5Int32VXCvg"
require = draw.require
require("Ghostty", draw.digest(thin), draw.probe.PIN["sha256"])
data = thin.read_bytes()
require("ordinal", draw.probe.macho.read(data)["dylibs"][28]["name"], name)
require(
    "Darwin demand",
    [(n, w) for n, o, w in draw.probe.chained(data) if o == 29],
    [(getter, False)],
)
flags = [
    *swift,
    "-sdk",
    headers,
    "-Xcc",
    "-fno-implicit-module-maps",
    "-Xcc",
    f"-fmodule-map-file={source}/module.modulemap",
]
for mode, path in [
    ("-emit-module", "Darwin.swiftmodule"),
    ("-emit-object", "Signal.o"),
]:
    run(*flags, "-module-name", "Darwin", mode, source / "Signal.swift", "-o", path)
provider = out / Path(name).name
run(
    *ld,
    "-dylib",
    "-compatibility_version",
    "1",
    "-current_version",
    "1",
    "-install_name",
    name,
    "Signal.o",
    "-o",
    provider,
)
require("getter", exports(provider), {getter})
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
    source / "main.c",
    "-o",
    "main.o",
)
main = "/bin/signal"
client = out / "client"
cmd = [*ld, "-pagezero_size", "0x4000", "main.o", "Probe.o"]
libs = [files[n] for n in [draw.CORE, OBJC, SYSTEM]]
failure = s.run(
    [*cmd, *libs, "-o", "missing"], cwd=out, check=False, text=True, capture_output=True
)
require("failure", failure.returncode != 0, True)
require(
    "omission",
    {
        line.split()[-1]
        for line in failure.stderr.splitlines()
        if "undefined symbol:" in line
    },
    {getter},
)
run(*cmd, provider, *libs, "-o", client)
require("client", draw.probe.chained(client.read_bytes()), [(getter, 1, False)])
for path, deps in [(provider, []), (client, [name, draw.CORE, OBJC, SYSTEM])]:
    info = draw.probe.macho.read(path.read_bytes())
    require("signature", info["signature"]["kind"], "linker-signed")
    require(
        "loads",
        [(d["name"], d["kind"]) for d in info["dylibs"]],
        [(n, "load") for n in deps],
    )
    if path == provider:
        require("identity", info["id"], name)
        require(
            "provider",
            draw.digest(provider),
            "5d8f3e5a23a206e73b9da05dabb5bb1021496b7240c1dc8743e9d956817739e4",
        )
print("PASS SIG_IGN demand, export, single client bind and exact omission")
pins[name] = {"s1": "0x118000000", "s2": "0x73b400000"}
files[name] = str(provider)
replay(tstart, kernel, out, main, client, pins, files)
