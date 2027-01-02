# SPDX-License-Identifier: Apache-2.0
"""Build the arm64 CoreFoundation runtime and run a standalone client."""

import os
import subprocess as s
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.appkit import exports
from link.strict import CF, OBJC, SYSTEM
from link.ui_draw import check as draw
from link.ui_draw.check import DYLD

cache, runtime, src, sdk, layout, tstart, kernel, out, thin, cg, headers743 = (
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


cgid = "/usr/lib/swift/libswiftCoreGraphics.dylib"
cfid = "/usr/lib/swift/libswiftCoreFoundation.dylib"
require = draw.require
require("Ghostty", draw.digest(thin), draw.probe.PIN["sha256"])
data = thin.read_bytes()
require("ordinal 26", draw.probe.macho.read(data)["dylibs"][25]["name"], cfid)
rows = [(n, w) for n, o, w in draw.probe.chained(data) if o == 26]
demand = {n for n, w in rows if not w}
require("bind counts", (len(rows), len(demand)), (9, 9))
numeric = {n for n in demand if n.startswith("_$s12CoreGraphics7CGFloat")}
require("CGFloat demand", len(numeric), 4)
provider = out / Path(cfid).name
graphics = cg / Path(cgid).name
draw.require(
    "cg",
    draw.digest(graphics),
    "523fe9a8b3eb1d4da211aae64d473188b1f07015b09f57d37e8bd1f3c25e3760",
)
flags = [
    *swift,
    "-sdk",
    headers,
    "-Xcc",
    f"-F{headers}/System/Library/Frameworks",
    "-Xcc",
    "-fno-implicit-module-maps",
    "-Xcc",
    f"-fmodule-map-file={HERE}/module.modulemap",
    "-Xcc",
    "-DTARGET_OS_WASI=0",
]
for mode, name in [
    ("-emit-module", "CoreFoundation.swiftmodule"),
    ("-emit-object", "Core.o"),
]:
    run(
        *flags,
        "-module-name",
        "CoreFoundation",
        "-import-underlying-module",
        mode,
        HERE / "Core.swift",
        "-o",
        name,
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
libs = [files[n] for n in [draw.CORE, OBJC, SYSTEM, CF]]
run(
    *ld,
    "-dylib",
    "-compatibility_version",
    "1",
    "-current_version",
    "1",
    "-install_name",
    cfid,
    "Core.o",
    *libs,
    "-reexport_library",
    graphics,
    "-o",
    provider,
)
run(
    *flags,
    "-module-name",
    "Measure",
    "-I",
    out,
    "-I",
    cg,
    "-Xcc",
    f"-fmodule-map-file={headers743}/overlay.modulemap",
    "-emit-sil",
    HERE / "Probe.swift",
    "-o",
    "Probe.sil",
)
run(
    *flags,
    "-module-name",
    "Measure",
    "-I",
    out,
    "-I",
    cg,
    "-Xcc",
    f"-fmodule-map-file={headers743}/overlay.modulemap",
    "-emit-object",
    HERE / "Probe.swift",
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
    HERE / "main.c",
    "-o",
    "main.o",
)
main = "/bin/cf"
client = out / "client"
run(
    *ld,
    "-pagezero_size",
    "0x4000",
    "-L",
    cg,
    "main.o",
    "Probe.o",
    provider,
    *libs,
    "-o",
    client,
)
require(
    "provider hash",
    draw.digest(provider),
    "72d024caec7bf896f0ad87d79e2cb467cc3391c09313f785c3e116f64ebd436b",
)
require("direct", exports(provider) & demand, demand - numeric)
require("re-exported", exports(graphics) & demand, numeric)
require(
    "equality witness",
    "shared CFData: Equatable module CoreFoundation {\n  method #Equatable."
    in (out / "Probe.sil").read_text(),
    True,
)
common = [draw.CORE, OBJC, SYSTEM, CF]
for image, loads, count in [
    (provider, common + [cgid], 5),
    (client, [cfid, *common], 33),
]:
    raw = image.read_bytes()
    info = draw.probe.macho.read(raw)
    require("signature", info["signature"]["kind"], "linker-signed")
    require(
        "dependencies",
        [(d["name"], d["kind"]) for d in info["dylibs"]],
        [(n, "reexport" if n == cgid else "load") for n in loads],
    )
    bindings = draw.probe.chained(raw)
    require(
        "bindings",
        (len(bindings), all(0 < o <= len(loads) and not w for n, o, w in bindings)),
        (count, True),
    )
    if image == provider:
        require("identity", info["id"], cfid)
        require(
            "CF calls", {n for n, o, w in bindings if o == 4}, {"_CFEqual", "_CFHash"}
        )
    else:
        require("client ordinal one", {n for n, o, w in bindings if o == 1}, demand)
for label, extra, want in [
    ("neither", [], demand),
    ("graphics", [graphics], demand - numeric),
]:
    failure = s.run(
        [
            *ld,
            "-pagezero_size",
            "0x4000",
            "main.o",
            "Probe.o",
            *extra,
            *libs,
            "-o",
            label,
        ],
        cwd=out,
        check=False,
        text=True,
        capture_output=True,
    )
    require("failure", failure.returncode != 0, True)
    require(
        label,
        {
            line.split()[-1]
            for line in failure.stderr.splitlines()
            if "undefined symbol:" in line
        },
        want,
    )
print("PASS nine chained names, five direct and four re-exported, both omissions")
pins[cgid] = {"s1": "0x110000000", "s2": "0x733400000"}
pins[cfid] = {"s1": "0x114000000", "s2": "0x737400000"}
files[cgid] = str(graphics)
files[cfid] = str(provider)


def boot(slide):
    dest = out / slide
    value = "0x100000000" if slide == "s1" else "0x723400000"
    cmd = [
        tstart,
        "--aliases",
        "--verify-signatures",
        "--large-store",
        "--main",
        main,
        "--arg",
        main,
        "--interp",
        DYLD + "=" + files[DYLD],
        "--interp-slide",
        pins[DYLD][slide],
        "--out",
        dest,
        "--image",
        main + "=" + str(client),
        "--slide",
        main + "=" + value,
    ]
    for n in pins:
        if n != DYLD:
            cmd += ["--image", n + "=" + files[n], "--slide", n + "=" + pins[n][slide]]
    if slide == "s2":
        cmd += [
            "--store-va",
            "0xb00004000",
            "--handoff-va",
            "0xc00000000",
            "--stack-top",
            "0x7fffffffc000",
        ]
    with dest.with_suffix(".log").open("w") as plan:
        s.run(cmd, check=True, stdout=plan)
    boot = [
        "qemu-system-aarch64",
        "-accel",
        "tcg",
        "-M",
        "virt",
        "-cpu",
        "max",
        "-m",
        "512",
        "-display",
        "none",
        "-device",
        "ramfb",
        "-nic",
        "none",
        "-monitor",
        "none",
        "-serial",
        "stdio",
        "-no-reboot",
        "-kernel",
        kernel,
    ]
    for name, addr in [("launch.bin", "0x47fc0000"), ("ram.bin", "0x48000000")]:
        boot += ["-device", f"loader,file={dest / name},addr={addr},force-raw=on"]
    log = dest / "serial.log"
    with log.open("w") as stream:
        s.run(boot, stdout=stream, stderr=s.STDOUT, timeout=40, check=True)
    serial = log.read_text()
    print(slide, serial.splitlines()[-1])
    draw.require("exit", "C05 K EXIT status=37 " in serial, True)


with ThreadPoolExecutor(2) as pool:
    list(pool.map(boot, ["s1", "s2"]))
