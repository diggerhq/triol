# SPDX-License-Identifier: Apache-2.0
"""Strict ARM64 SecurityInterface provider and read-only inspector probe."""

import hashlib
import ssl
import subprocess as sp
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here.parents[3] / "integration/ghostty"))
import probe

darling, sdk, ca, out = (Path(arg).resolve() for arg in sys.argv[1:])
out.mkdir()
headers = darling / "Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
inc = darling / "src/frameworks/SecurityInterface/include"
for name, digest in (
    (
        "SFCertificatePanel",
        "2e6c6aee19f969a07814a80c7806e3c47a3d68f207e4d37750a252c8a686ad75",
    ),
    (
        "SFCertificateView",
        "f2b120c963676e4b19e116fe4b9a7d2d2938c314a4ae4d90d1de3bfa5a1baf7c",
    ),
):
    if (
        hashlib.sha256(
            (inc / "SecurityInterface" / (name + ".h")).read_bytes()
        ).hexdigest()
        != digest
    ):
        sys.exit("unexpected header " + name)
with (out / "certs.h").open("w") as f:
    for i, (name, digest) in enumerate(
        (
            (
                "firstDER",
                "8ecde6884f3d87b1125ba31ac3fcb13d7016de7f57cc904fe1cb97c6ae98196e",
            ),
            (
                "secondDER",
                "1ba5b2aa8c65401a82960118f80bec4f62304d83cec4713a19c39c011ea46db4",
            ),
        ),
        1,
    ):
        der = ssl.PEM_cert_to_DER_cert((ca / f"Amazon_Root_CA_{i}.crt").read_text())
        if hashlib.sha256(der).hexdigest() != digest:
            sys.exit("unexpected test certificate")
        print(
            "static const unsigned char",
            name,
            "[]={",
            ",".join(map(str, der)),
            "};",
            file=f,
        )
for name in ("panel", "client"):
    sp.run(
        [
            "clang",
            "-target",
            "arm64-apple-macos14",
            "-isysroot",
            headers,
            "-F",
            headers / "System/Library/Frameworks/CoreServices.framework/Frameworks",
            "-fblocks",
            "-fno-objc-arc",
            "-O2",
            "-Wno-incomplete-implementation",
            "-Werror",
            "-I",
            inc,
            "-I",
            out,
            "-c",
            here / (name + ".m"),
            "-o",
            out / (name + ".o"),
        ],
        check=True,
    )
fw = "/System/Library/Frameworks/"
identity = fw + "SecurityInterface.framework/Versions/A/SecurityInterface"
security = fw + "Security.framework/Versions/A/Security"
appkit = fw + "AppKit.framework/Versions/C/AppKit"
deps = [
    appkit,
    security,
    fw + "Foundation.framework/Versions/C/Foundation",
    fw + "CoreFoundation.framework/Versions/A/CoreFoundation",
    "/usr/lib/libobjc.A.dylib",
    "/usr/lib/libSystem.B.dylib",
]
ld = [
    "ld64.lld",
    "-arch",
    "arm64",
    "-platform_version",
    "macos",
    "14",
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
libs = [sdk / path.lstrip("/") for path in deps]
image = out / "SecurityInterface"
sp.run(
    [
        *ld,
        "-dylib",
        "-install_name",
        identity,
        "-compatibility_version",
        "1",
        "-current_version",
        "55109.30.2",
        out / "panel.o",
        *libs,
        "-o",
        image,
    ],
    check=True,
)
panel = "_OBJC_CLASS_$_SFCertificatePanel"
expected = {
    f"_OBJC_{kind}_$_SFCertificate{cls}"
    for kind in ("CLASS", "METACLASS")
    for cls in ("Panel", "View")
}
if set(sp.check_output(["llvm-nm", "-gjU", image], text=True).splitlines()) != expected:
    sys.exit("unexpected exports")
methods = sp.check_output(["llvm-nm", image], text=True)
calls = sp.check_output(
    ["llvm-objdump", "--macho", "--section=__TEXT,__objc_methname", out / "client.o"],
    text=True,
)
# Clang folds [[SFCertificatePanel alloc] init] into objc_alloc_init.
if (
    "_objc_alloc_init"
    in sp.check_output(["llvm-nm", "-ju", out / "client.o"], text=True).splitlines()
):
    calls += " init"
for cls, selectors in {
    "Panel": (
        "init",
        "beginSheetForWindow:modalDelegate:didEndSelector:contextInfo:trust:showGroup:",
        "certificateView",
    ),
    "View": (
        "setDisplayTrust:",
        "setEditableTrust:",
        "setDisplayDetails:",
        "setDetailsDisclosed:",
    ),
}.items():
    for sel in selectors:
        if f"-[SFCertificate{cls} {sel}]" not in methods or sel not in calls.split():
            sys.exit("missing Legacy selector " + sel)
command = [
    *ld,
    "-pagezero_size",
    "0x4000",
    out / "client.o",
    *libs,
    "-o",
    out / "client",
]
negative = sp.run(command, check=False, text=True, capture_output=True)
(out / "omit.log").write_text(negative.stderr)
errors = [
    s.split("error: ", 1)[1] for s in negative.stderr.splitlines() if "error: " in s
]
if not negative.returncode or errors != ["undefined symbol: " + panel]:
    sys.exit(negative.stderr)
sp.run([*command, image], check=True)
for path in (image, out / "client"):
    data = path.read_bytes()
    loads = [row["name"] for row in probe.macho.read(data)["dylibs"]]
    if loads != deps + ([identity] if path != image else []):
        sys.exit(str(loads))
    bindings = {}
    for sym, ordinal, weak in probe.chained(data):
        if weak or not 0 < ordinal <= len(loads):
            sys.exit(sym)
        bindings[sym] = loads[ordinal - 1]
    if path == image:
        names = {
            "_SecCertificate" + s
            for s in (
                "CopyIssuerSummary",
                "CopySerialNumberData",
                "CopySubjectSummary",
                "GetTypeID",
                "NotValidAfter",
                "NotValidBefore",
            )
        }
        names.update(("_SecTrustGetTypeID", "_SecTrustCopyInputCertificates"))
        if {
            s for s in bindings if s.startswith("_Sec") or bindings[s] == security
        } != names or any(bindings[s] != security for s in names):
            sys.exit("unexpected security APIs")
    elif bindings.get(panel) != identity:
        sys.exit("incorrect panel binding")
    print(path.name, hashlib.sha256(data).hexdigest(), len(bindings), "strict imports")
