# SPDX-License-Identifier: Apache-2.0
"""Build the arm64 numeric CoreGraphics runtime and run a standalone client."""

import os
import subprocess as s
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.strict import OBJC, SYSTEM
from link.ui_draw import check as draw
from link.ui_draw.check import DYLD
from link.ui_font import check as font

host_only = sys.argv[1:2] == ["--host-only"]
paths = [Path(p).resolve() for p in sys.argv[2 if host_only else 1 :]]
cache, runtime, src, sdk, layout, *rest = paths
if not host_only:
    tstart, kernel, *rest = rest
if len(rest) not in (1, 2):
    raise SystemExit("check.py [--host-only] CACHE RUNTIME SRC SDK LAYOUT [TSTART KERNEL] OUT [THIN]")
out = rest[0]
thin = rest[1] if len(rest) == 2 else None
out.mkdir()
pins, files = draw.inputs(SimpleNamespace(layout=layout, runtime=runtime))
original = (
    src
    / "darling-corefoundation/submodules/swift-corelibs-foundation/Sources/Foundation/CGFloat.swift"
)
draw.require(
    "CGFloat source",
    draw.digest(original),
    "1018bce7cfb0b0a9c6d5526256beda571dc0f8005810ba35f9a26719c06eb23b",
)
raw = original.read_text()
cg = out / "CGFloat.swift"
numeric = "".join(raw.splitlines(keepends=True)[:642])
start = numeric.index("    // FIXME(integers)")
end = numeric.index("    @_transparent", start)
cg.write_text(
    numeric[:start]
    + """    public init?<T: BinaryInteger>(exactly source: T) {
        guard let value = NativeType(exactly: source) else { return nil }
        self.native = value
    }

"""
    + numeric[end:]
    + "\nextension CGFloat: Sendable {}\n"
    + raw[raw.index("extension CGFloat : _CVarArgPassedAsDouble") :]
)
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


cgid = "/System/Library/Frameworks/CoreGraphics.framework/Versions/A/CoreGraphics"
demand = set()
module_map = HERE / ("overlay.modulemap" if thin else "module.modulemap")
imports = [
    "-Xcc",
    f"-F{headers}/System/Library/Frameworks",
    "-Xcc",
    "-fno-implicit-module-maps",
    "-Xcc",
    f"-fmodule-map-file={module_map}",
    "-Xcc",
    "-DTARGET_OS_WASI=0",
]
if thin:
    draw.require("Ghostty", draw.digest(thin), draw.probe.PIN["sha256"])
    data = thin.read_bytes()
    draw.require(
        "overlay ordinal",
        draw.probe.macho.read(data)["dylibs"][46]["name"],
        font.GRAPHICS,
    )
    demand = {n for n, o, w in draw.probe.chained(data) if o == 47 and not w}
    draw.require("direct overlay imports", len(demand), 7)
    run(
        "swiftc",
        "-swift-version",
        "6",
        "-Xcc",
        f"-fmodule-map-file={module_map}",
        "-Xcc",
        f"-I{headers}/System/Library/Frameworks/CoreFoundation.framework/Headers",
        "-module-name",
        "CoreGraphics",
        cg,
        HERE / "Overlay.swift",
        HERE / "Coding.swift",
        "-o",
        "coding",
    )
    run(out / "coding")

for mode, name in [
    ("-emit-module", "CoreGraphics.swiftmodule"),
    ("-emit-object", "CGFloat.o"),
]:
    run(
        *swift,
        "-module-name",
        "CoreGraphics",
        "-sdk",
        headers if thin else runtime / "sysroot",
        *(imports if thin else []),
        mode,
        cg,
        *([HERE / "Overlay.swift"] if thin else []),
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
overlay = out / Path(font.GRAPHICS).name
libs = [files[n] for n in [draw.CORE, OBJC, SYSTEM]]
run(
    *ld,
    "-dylib",
    "-compatibility_version",
    "1",
    "-current_version",
    "1",
    *libs,
    *([files[cgid]] if thin else []),
    "-install_name",
    font.GRAPHICS,
    "CGFloat.o",
    "-o",
    overlay,
)
flags = [
    *swift,
    "-module-name",
    "Measure",
    "-sdk",
    headers,
    "-I",
    out,
    *imports,
    HERE / "Exact.swift",
    HERE / "Probe.swift",
]
if thin:
    flags.extend(["-D", "OVERLAY", HERE / "Pixels.swift"])
    run(
        cache / "tc/usr/bin/clang",
        "-target",
        draw.TARGET,
        "-isysroot",
        headers,
        "-O2",
        "-c",
        HERE / "Pixels.c",
        "-o",
        "pixels.o",
    )
for mode, name in [("-emit-ir", "Probe.ll"), ("-emit-object", "Probe.o")]:
    run(*flags, mode, "-o", name)
run(
    cache / "tc/usr/bin/clang",
    "-target",
    draw.TARGET,
    "-isysroot",
    headers,
    "-O2",
    "-c",
    *(["-DOVERLAY"] if thin else []),
    HERE / "main.c",
    "-o",
    "main.o",
)
main = "/bin/geometry"
client = out / "client"
run(
    *ld,
    "-pagezero_size",
    "0x4000",
    "main.o",
    *(["pixels.o"] if thin else []),
    "Probe.o",
    overlay,
    files[cgid],
    *libs,
    "-o",
    client,
)

desc = "_$s12CoreGraphics7CGFloatVMn"
exact = "_$s12CoreGraphics7CGFloatV7exactlyACSgx_tcSzRzlufC"
draw.require(
    "runtime",
    draw.digest(overlay),
    "523fe9a8b3eb1d4da211aae64d473188b1f07015b09f57d37e8bd1f3c25e3760"
    if thin
    else "9e1e5dfc24d515b99886d82b81677ea4478a98f375eef123155345c5c4d4d0f3",
)
missing = s.run(
    [
        *ld,
        "-pagezero_size",
        "0x4000",
        "main.o",
        *(["pixels.o"] if thin else []),
        "Probe.o",
        files[cgid],
        *libs,
        "-o",
        "omitted",
    ],
    cwd=out,
    check=False,
    capture_output=True,
    text=True,
)
(out / "omitted.log").write_text(missing.stderr)
draw.require("missing overlay", missing.returncode != 0, True)
for symbol in demand | {desc, exact}:
    draw.require(
        "omitted " + symbol, "undefined symbol: " + symbol in missing.stderr, True
    )
api = font.exports(overlay)
draw.require("covered", demand - api, set())
draw.require("exports", len(api), 173 if thin else 160)
draw.require(
    "runtime API",
    {desc, exact, "_$s12CoreGraphics7CGFloatVN", "_$s12CoreGraphics7CGFloatVMa"} - api,
    set(),
)
if thin:
    provider = font.inspect(
        overlay, font.GRAPHICS, [draw.CORE, OBJC, SYSTEM, cgid], [201, 0, 2, 3]
    )
    draw.require(
        "C drawing",
        {n for n, o, w in provider if o == 4},
        {"_CGColorCreateGenericGray", "_CGContextDrawImage", "_CGContextDrawTiledImage"},
    )
else:
    font.inspect(overlay, font.GRAPHICS, [draw.CORE, OBJC, SYSTEM], [193, 0, 2])
bindings = draw.probe.chained(client.read_bytes())
expected = demand | {desc, exact}
if thin:
    expected.add("_$sSo6CGSizeV12CoreGraphicsE2eeoiySbAB_ABtFZ")
draw.require(
    "client overlay bindings", {n for n, o, w in bindings if o == 1 and not w}, expected
)
geometry = {"_CGRectInset", "_CGRectGetMaxX"}
if thin:
    geometry.update(
        {
            "_CGColorSpaceRelease",
            "_CGContextRelease",
            "_CGImageRelease",
            "_CGContextSetInterpolationQuality",
            "_CGBitmapContextCreate",
            "_CGBitmapContextCreateImage",
            "_CGColorSpaceCreateDeviceRGB",
            "_CGColorGetComponents",
            "_CGColorGetNumberOfComponents",
            "_CGColorGetAlpha",
            "_CGContextSetFillColorWithColor",
            "_CGContextFillRect",
            "_CGContextSetBlendMode",
        }
    )
draw.require("C geometry", {n for n, o, w in bindings if o == 2 and not w}, geometry)
ir = (out / "Probe.ll").read_text()
draw.require(
    "scalar ABI",
    'define swiftcc double @"$s7Measure5scaley12CoreGraphics7CGFloatVAEF"(double '
    in ir,
    True,
)
draw.require("rect ABI", "@CGRectInset([4 x double]" in ir, True)
local = out / "linux"
local.mkdir()
run(
    "swiftc",
    "-swift-version",
    "6",
    "-enable-library-evolution",
    "-emit-library",
    "-emit-module",
    "-emit-module-path",
    local / "CoreGraphics.swiftmodule",
    "-module-name",
    "CoreGraphics",
    cg,
    "-o",
    local / "libCoreGraphics.so",
)
run(
    "swiftc",
    "-swift-version",
    "6",
    "-parse-as-library",
    "-I",
    local,
    "-L",
    local,
    "-lCoreGraphics",
    HERE / "Host.swift",
    HERE / "Exact.swift",
    "-o",
    local / "test",
)
s.run([local / "test"], check=True, env=dict(os.environ, LD_LIBRARY_PATH=str(local)))

if host_only:
    print("PASS host checks only; no guest staging")
    raise SystemExit(0)

pins[font.GRAPHICS] = {"s1": "0x110000000", "s2": "0x733400000"}
files[font.GRAPHICS] = str(overlay)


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
    if thin and "pixels passed\n" not in serial:
        raise ValueError(serial[-600:])
    if "CGFloat passed\n" not in serial or "C05 K EXIT status=0 " not in serial:
        raise ValueError(serial[-600:])


with ThreadPoolExecutor(2) as pool:
    list(pool.map(boot, ["s1", "s2"]))
