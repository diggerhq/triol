# SPDX-License-Identifier: Apache-2.0
"""Build the arm64 Swift Dispatch overlay and run a standalone client."""

import argparse
import os
import subprocess as s
import sys
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.appkit import exports
from link.cf_overlay.boot import boot_logs, replay
from link.strict import OBJC, SYSTEM
from link.ui_draw import check as draw

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("paths", nargs=11, type=Path, metavar="INPUT")
timing = parser.add_mutually_exclusive_group()
timing.add_argument(
    "--packed-control",
    action="store_true",
    help="Require early return (22) on both layouts with the original veneer",
)
timing.add_argument(
    "--timed",
    type=Path,
    help="Use split-argument kernel dylib and require a 5ms timeout",
)
parser.add_argument(
    "--future", action="store_true", help="Require real future callback delivery"
)
args = parser.parse_args()
if args.packed_control and args.future:
    parser.error("the packed baseline stops before future callback delivery")
cache, runtime, src, sdk, layout, tstart, kernel, out, thin, mod, combine = (
    p.resolve() for p in args.paths
)
controls = []
if args.timed or args.packed_control:
    controls.append("-DTIMED")
if args.future:
    controls.append("-DFUTURE")
out.mkdir()
pins, files = draw.inputs(SimpleNamespace(layout=layout, runtime=runtime))
res = runtime / "res"
headers = src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
swift = [
    cache / "tc/usr/bin/swiftc",
    "-frontend",
    "-swift-version",
    "5",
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
dispatch = "/usr/lib/system/libdispatch.dylib"
combine_id = "/System/Library/Frameworks/Combine.framework/Versions/A/Combine"
name = "/usr/lib/swift/libswiftDispatch.dylib"
concurrency = "/usr/lib/swift/libswift_Concurrency.dylib"
provider = out / "libswiftDispatch.dylib"
files[combine_id] = str(combine)
files[concurrency] = str(runtime / "install/lib/swift/libswift_Concurrency.dylib")
files[name] = str(provider)
for i, n in enumerate([name, combine_id, concurrency]):
    pins[n] = {
        "s1": hex(0x110000000 + i * 0x4000000),
        "s2": hex(0x733400000 + i * 0x4000000),
    }
require = draw.require
if args.timed:
    require(
        "timed veneer",
        draw.digest(args.timed),
        "fc210f3f60d80db7c3dd763b96ab4b5413484496e7f1c807081e9e0e7f21e0ba",
    )
    files["/usr/lib/system/libsystem_kernel.dylib"] = str(args.timed.resolve())
require(
    "Combine",
    draw.digest(combine),
    "dad67e619fbd5bf45458a0ace56e0c4dc3b081e31a2fd50a7ce8567ecefb426d",
)
require(
    "Concurrency",
    draw.digest(Path(files[concurrency])),
    "fabe6c79c71b155a773cf6a2c8f4b75b2025fd46d524aaa8e607cae0eb14cd9a",
)
require("Ghostty", draw.digest(thin), draw.probe.PIN["sha256"])
data = thin.read_bytes()
require("ordinal", draw.probe.macho.read(data)["dylibs"][29]["name"], name)
rows = [(n, w) for n, o, w in draw.probe.chained(data) if o == 30]
demand = {n for n, w in rows if not w}
require("strong imports", (len(rows), len(demand)), (34, 34))
deps = [dispatch, combine_id, draw.CORE, OBJC, SYSTEM]
libs = [files[n] for n in deps]
main = "/bin/queues"
client = out / "client"
flags = [
    *swift,
    "-sdk",
    headers,
    "-Xcc",
    "-fno-implicit-module-maps",
    "-Xcc",
    f"-fmodule-map-file={HERE}/module.modulemap",
    "-Xcc",
    "-DTARGET_OS_WASI=0",
    "-I",
    mod,
    "-I",
    mod / "COpenCombineHelpers/include",
]
for mode, path in [
    ("-emit-object", "Swift.o"),
    ("-emit-module", "Dispatch.swiftmodule"),
]:
    run(
        *flags,
        "-module-name",
        "Dispatch",
        mode,
        HERE / "Queue.swift",
        HERE / "Scheduler.swift",
        "-o",
        path,
    )
run(
    cache / "tc/usr/bin/clang",
    "-target",
    draw.TARGET,
    "-isysroot",
    headers,
    "-O2",
    "-fblocks",
    "-c",
    HERE / "Item.m",
    "-o",
    "Item.o",
)
run(
    *ld,
    "-dylib",
    "-compatibility_version",
    "1",
    "-current_version",
    "1",
    "-install_name",
    name,
    "Swift.o",
    "Item.o",
    *libs,
    "-o",
    provider,
)
run(
    *flags,
    "-I",
    out,
    "-module-name",
    "Probe",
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
    "-fblocks",
    *controls,
    "-c",
    HERE / "main.m",
    "-o",
    "main.o",
)
cmd = [*ld, "-pagezero_size", "0x4000", "main.o", "Probe.o"]
run(*cmd, provider, *libs, "-o", client)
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
    require("strong", all(1 <= o <= len(loads) and not w for n, o, w in bindings), True)
    first = {n for n, o, w in bindings if o == 1}
    if path == provider:
        require("identity", info["id"], name)
        require("exports", exports(provider) & demand, demand)
        require(
            "native calls",
            [sum(o == i for _, o, _ in bindings) for i in range(1, 6)],
            [18, 19, 104, 6, 5],
        )
        require(
            "dispatch",
            {
                "_dispatch_async",
                "_dispatch_after",
                "_dispatch_semaphore_wait",
                "_dispatch_semaphore_signal",
                "_dispatch_block_cancel",
                "_dispatch_source_set_timer",
            }
            <= first,
            True,
        )
    else:
        require("client", first & demand, demand)
        require("extra", len(first - demand), 4)
failure = s.run(
    [*cmd, *libs, "-o", "missing"], check=False, cwd=out, text=True, capture_output=True
)
require("omission", failure.returncode != 0, True)
require(
    "missing names",
    {
        line.split()[-1]
        for line in failure.stderr.splitlines()
        if "undefined symbol:" in line
    },
    first,
)
print(
    "PASS 34 strong imports, strict consumer, native calls and omission",
    draw.digest(provider),
)
if args.packed_control:
    for serial in boot_logs(tstart, kernel, out, main, client, pins, files):
        require(
            "baseline reached timed wait", "swift passed" in serial.splitlines(), True
        )
        require("baseline returned early", "C05 K EXIT status=22 " in serial, True)
        require("baseline timeout", "timeout passed" in serial.splitlines(), False)
else:
    for serial in replay(tstart, kernel, out, main, client, pins, files):
        lines = serial.splitlines()
        require("Swift queue", "swift passed" in lines, True)
        if args.timed:
            require("timeout", "timeout passed" in lines, True)
        if args.future:
            require("future callback", "timer passed" in lines, True)
