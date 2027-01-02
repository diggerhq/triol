# SPDX-License-Identifier: Apache-2.0
"""Build and exercise the two legacy job entry points with signed providers."""

import argparse
import os
import subprocess as s
import sys
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.appkit import exports
from link.cf_overlay.boot import replay
from link.strict import CF, OBJC, SYSTEM
from link.ui_draw import check as draw

require = draw.require

parser = argparse.ArgumentParser(description=__doc__)
for name in [
    "cache",
    "runtime",
    "src",
    "sdk",
    "layout",
    "tstart",
    "kernel",
    "out",
    "sparkle",
]:
    parser.add_argument(name, type=lambda p: Path(p).resolve())
args = parser.parse_args()
cache, runtime, src, sdk, layout, tstart, kernel, out, sparkle = (
    args.cache,
    args.runtime,
    args.src,
    args.sdk,
    args.layout,
    args.tstart,
    args.kernel,
    args.out,
    args.sparkle,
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
LIB = "/System/Library/Frameworks/ServiceManagement.framework/Versions/A/ServiceManagement"
names = {
    "_SMJobSubmit",
    "_SMJobRemove",
    "_kSMDomainSystemLaunchd",
    "_kSMDomainUserLaunchd",
}
require(
    "Sparkle",
    draw.digest(sparkle),
    "88509b64a869e45bc02ffea26219caf3824c0003356cd0f8d0bb9798480b9148",
)
for mode, prefix in [("--bind", "_kSM"), ("--lazy-bind", "_SM")]:
    rows = s.check_output(
        ["llvm-objdump", "--macho", mode, sparkle], text=True
    ).splitlines()
    require(
        mode,
        sorted(r.split()[-1] for r in rows if " ServiceManagement " in r),
        sorted(n for n in names if n.startswith(prefix)),
    )
source = src / "darling/src/frameworks/ServiceManagement"
for name, sha in {
    "SMAppService.m": "1710d37ef6092c766e965623e361db27d96f9203711594e035f6a9c24bf34c57",
    "SMLegacy.m": "e7b910632e038689b2c14a02f87a7bb167264b7a8fd6686bfc1d5e88318bc882",
    "ServiceManagement.c": "c322cb5fa831a6b2a875880dd0fe7d41728b64db564fe920ad0910788efa6bc5",
}.items():
    require(name, draw.digest(source / name), sha)
# Only the conversion and launch_msg helpers before the SMAppService implementation.
(out / "requests.m").write_text(
    "".join((source / "SMAppService.m").read_text().splitlines(True)[:139])
)
(out / "names").write_text("".join(n + "\n" for n in sorted(names)))
cc = [
    tools / "clang",
    "-target",
    draw.TARGET,
    "-O2",
    "-isysroot",
    headers,
    f"-F{headers}/System/Library/Frameworks/CoreServices.framework/Frameworks",
    "-fblocks",
    "-DDARLING",
    f"-I{source}/include",
    f"-I{source}",
    "-c",
]
run(*cc, source / "SMLegacy.m", source / "ServiceManagement.c", "requests.m")
provider = out / "ServiceManagement"
foundation = "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation"
libs = [files[n] for n in [CF, foundation, OBJC, SYSTEM]]
run(
    *ld,
    "-dylib",
    "-install_name",
    LIB,
    "-compatibility_version",
    "1",
    "-current_version",
    "972.70.1",
    "-dead_strip",
    "-exported_symbols_list",
    "names",
    "SMLegacy.o",
    "ServiceManagement.o",
    "requests.o",
    *libs,
    files["/usr/lib/system/liblaunch.dylib"],
    "-o",
    provider,
)
require("exports", exports(provider), names)
run(*cc, HERE / "main.m")
client = out / "client"
cmd = [*ld, "-pagezero_size", "0x4000", "main.o"]
omit(cmd + libs, names)
run(*cmd, provider, *libs, "-o", client)
require(
    "client",
    sorted((n, w) for n, o, w in draw.probe.chained(client.read_bytes()) if o == 1),
    sorted((n, False) for n in names),
)
print(
    "PASS Sparkle binds, provider, client omission", draw.digest(provider), flush=True
)
pins[LIB] = {"s1": "0x118000000", "s2": "0x73b400000"}
files[LIB] = str(provider)
replay(tstart, kernel, out, "/bin/service", client, pins, files)
