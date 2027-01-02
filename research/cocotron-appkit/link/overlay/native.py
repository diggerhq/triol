# SPDX-License-Identifier: Apache-2.0
"""Build and exercise the two Swift AppKit entry points with signed providers."""

import argparse
import os
import subprocess as s
import sys
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.cf_overlay.boot import replay
from link.overlay.check import BELL, LAUNCH, LIB, require, verify
from link.strict import CF, OBJC, SYSTEM
from link.ui_draw import check as draw

parser = argparse.ArgumentParser(description=__doc__)
for name in ["cache", "runtime", "src", "sdk", "layout", "tstart", "kernel", "out", "thin"]:
    parser.add_argument(name, type=lambda p: Path(p).resolve())
parser.add_argument(
    "--bell",
    action="store_true",
    help="exercise the currently failing NSDisplay beep path",
)
args = parser.parse_args()
cache, runtime, src, sdk, layout, tstart, kernel, out, thin = (
    args.cache,
    args.runtime,
    args.src,
    args.sdk,
    args.layout,
    args.tstart,
    args.kernel,
    args.out,
    args.thin,
)
out.mkdir()
pins, files = draw.inputs(SimpleNamespace(runtime=runtime, layout=layout))
tools = cache / "tc/usr/bin"
headers = src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"


def run(*cmd):
    s.run(
        cmd,
        cwd=out,
        env=dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs")),
        check=True,
    )


def omit(cmd, names):
    result = s.run(
        [*cmd, "-o", "missing"], cwd=out, capture_output=True, text=True, check=False
    )
    require("failed", result.returncode != 0, True)
    require(
        "omission",
        {
            line.split()[-1]
            for line in result.stderr.splitlines()
            if "undefined symbol:" in line
        },
        names,
    )


ld = [
    "ld64.lld",
    "-arch",
    "arm64",
    "-platform_version",
    "macos",
    "27",
    "27",
    "-Z",
    "-syslibroot",
    sdk,
    "-ignore_auto_link",
    "-fixup_chains",
    "-no_uuid",
    "-adhoc_codesign",
    "-undefined",
    "error",
    "--error-limit=0",
]
run(
    tools / "swiftc",
    "-frontend",
    "-parse-stdlib",
    "-parse-as-library",
    "-module-name",
    "AppKit",
    "-target",
    draw.TARGET,
    "-O",
    "-enable-experimental-feature",
    "Extern",
    "-emit-object",
    HERE / "Overlay.swift",
    "-o",
    "Overlay.o",
)
link = [
    *ld,
    "-dylib",
    "-install_name",
    LIB,
    "-compatibility_version",
    "1",
    "-current_version",
    "1",
    "Overlay.o",
]
provider = out / "libswiftAppKit.dylib"
omit(link, {"_NSApplicationMain", "_NSBeep"})
run(*link, files[draw.APP], "-o", provider)
verify(thin.read_bytes(), provider)
run(
    tools / "clang",
    "-target",
    draw.TARGET,
    "-O2",
    "-isysroot",
    headers,
    f"-F{headers}/System/Library/Frameworks/CoreServices.framework/Frameworks",
    "-fblocks",
    "-DDARLING",
    "-c",
    HERE / "main.m",
    "-o",
    "main.o",
)
client = out / "client"
cmd = [*ld, "-pagezero_size", "0x4000", "main.o"]
foundation = "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation"
libs = [files[n] for n in [draw.APP, foundation, OBJC, SYSTEM, CF]]
omit(cmd + libs, {LAUNCH, BELL})
run(*cmd, provider, *libs, "-o", client)
require(
    "direct",
    sorted((n, w) for n, o, w in draw.probe.chained(client.read_bytes()) if o == 1),
    sorted([(LAUNCH, False), (BELL, False)]),
)
print("PASS ordinal 46, omissions", draw.digest(provider), flush=True)
pins[LIB] = {"s1": "0x118000000", "s2": "0x73b400000"}
files[LIB] = str(provider)
replay(
    tstart,
    kernel,
    out,
    "/bin/kit-bell" if args.bell else "/bin/kit",
    client,
    pins,
    files,
)

for slide in ("s1", "s2"):
    lines = (out / slide / "serial.log").read_text().splitlines()
    expected = (
        ["calling beep", "beep returned"]
        if args.bell
        else [
            "calling main",
            "will launch",
            "did launch",
            "posted",
            "event observed",
            "main returned",
        ]
    )
    require("sequence", [line for line in lines if line in expected], expected)
