# SPDX-License-Identifier: Apache-2.0
"""Build and exercise the Sparkle script and configuration classes with signed providers."""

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
LIB = "/System/Library/Frameworks/WebKit.framework/Versions/A/WebKit"
names = {
    "_OBJC_CLASS_$_" + n
    for n in [
        "WKUserScript",
        "WKUserContentController",
        "WKWebViewConfiguration",
        "WKContentRuleListStore",
        "WebPreferences",
    ]
}
missing = {"_OBJC_CLASS_$_WKWebView", "_OBJC_CLASS_$_WebView"}
require(
    "Sparkle",
    draw.digest(sparkle),
    "88509b64a869e45bc02ffea26219caf3824c0003356cd0f8d0bb9798480b9148",
)

rows = s.check_output(
    ["llvm-objdump", "--macho", "--bind", sparkle], text=True
).splitlines()
require(
    "class binds",
    sorted(r.split()[-1] for r in rows if " WebKit " in r),
    sorted(names | missing),
)
source = src / "darling/src/frameworks/WebKit"
arc = [
    "WKUserScript",
    "WKUserContentController",
    "WKWebViewConfiguration",
    "WKContentRuleListStore",
    "WKPreferences",
    "WKHTTPCookieStore",
    "WKWebsiteDataStore",
]
manual = [
    "WKWebpagePreferences",
    "WKProcessPool",
    "WKContentRuleList",
    "WKWebsiteDataRecord",
    "WKError",
]
for row in (HERE / "sources.sha256").read_text().splitlines():
    sha, name = row.split()
    require(name, draw.digest(source / "src" / name), sha)
# Retain the implemented legacy preferences only, with normal NSObject dispatch.
legacy = (
    (source / "src/WebPreferences.m")
    .read_text()
    .split("- (NSMethodSignature *)methodSignatureForSelector:")[0]
)
(out / "WebPreferences.m").write_text(
    legacy.replace("#import <darling-stub-forwarding.h>", "") + "@end\n"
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

cc.extend(["-idirafter", src / "darling/src/include"])
run(*cc, "-fobjc-arc", *[source / "src" / (name + ".m") for name in arc])
run(*cc, *[source / "src" / (name + ".m") for name in manual], "WebPreferences.m")
provider = out / "WebKit"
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
    "605.1.33",
    "-dead_strip",
    "-exported_symbols_list",
    "names",
    *[name + ".o" for name in arc + manual + ["WebPreferences"]],
    *libs,
    files["/usr/lib/system/libdispatch.dylib"],
    "-o",
    provider,
)
require("exports", exports(provider), names)
run(*cc, HERE / "main.m")
client = out / "client"
cmd = [*ld, "-pagezero_size", "0x4000", "main.o"]
omit(cmd + libs, names)
run(*cc, "-DREQUIRE_VIEWS", HERE / "main.m", "-o", "views.o")
omit([*cmd[:-1], "views.o", provider, *libs], missing)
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
replay(tstart, kernel, out, "/bin/scripts", client, pins, files)
