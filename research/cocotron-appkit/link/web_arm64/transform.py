# SPDX-License-Identifier: Apache-2.0
"""Build pinned Darwin LibXslt and replay only the standalone transform client."""

import argparse
import hashlib
import re
import subprocess as sp
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.cf_overlay.boot import draw, replay

LIB = "/usr/lib/libxslt.1.dylib"
XML = "/usr/lib/libxml2.2.dylib"
SYSTEM = "/usr/lib/libSystem.B.dylib"
XSLT_PIN = "8312590496ac77b7d1872c15863697dc5c439c9b1854ee7c08ef81d23d295139"
DARLING = "2e20fd3dfb6c93ffa52a38288c779be77bd256a0"
ARCHIVES = {
    "libxslt": (
        "09ce226d115ccd28b78683496cd6309fc722c369",
        "6d9c6d6d4111bbee6691132858012bf4dbe7240f86410703a3dc9fd25d7b184c",
    ),
    "bootstrap_cmds": (
        "8a7a7a7d5eed5ef304e0ac2b8ce8766456b3f162",
        "c8ce87eeabbefdb1ca1f87ec228e2ad785d80a4f09bb208106c104dc2c7e8347",
    ),
    "WebKit": (
        "30ac25c3dc8b3ddf0b06ae46f83d0097aa4becb1",
        "dade960b568fc1ad55791822f9d5287fa0e9ca8ba4968a6751317948a9e7a073",
    ),
}
require = draw.require


def extract(a, name, archive):
    rev, digest = ARCHIVES[name]
    tree = sp.check_output(
        ["git", "-C", a.darling, "ls-tree", DARLING, f"src/external/{name}"], text=True
    )
    require(name + " gitlink", tree.split()[2], rev)
    with archive.open("rb") as stream:
        require(
            name + " archive", hashlib.file_digest(stream, "sha256").hexdigest(), digest
        )
    path = a.out / "src/external" / name
    path.mkdir(parents=True)
    sp.run(["tar", "-xzf", archive, "--strip-components=1", "-C", path], check=True)
    return path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("darling", "runtime", "layout", "archive", "out", "tstart", "kernel"):
        parser.add_argument(arg, type=lambda s: Path(s).resolve())
    a = parser.parse_args()
    require(
        "Darling",
        sp.check_output(
            ["git", "-C", a.darling, "rev-parse", "HEAD"], text=True
        ).strip(),
        DARLING,
    )
    pins, files = draw.inputs(a)
    a.out.mkdir()
    (a.out / "Developer").symlink_to(a.darling / "Developer")
    sdk = a.darling / "Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    x = extract(a, "libxslt", a.archive)
    pre = x / "Pregenerated Files/include"
    block = (
        (x / "CMakeLists.txt").read_text().split("set(xslt_SRCS", 1)[1].split(")", 1)[0]
    )
    sources = [x / n for n in block.split()]
    require("source count", len(sources), 19)
    cc = [
        "clang",
        "-target",
        "arm64-apple-macos14.0",
        "-O2",
        f"-ffile-prefix-map={x}=/darling/libxslt",
        "-isysroot",
        sdk,
        f"-I{sdk}/usr/include/libxml2",
        f"-I{x}/libxslt",
        f"-I{x}/libxslt/libxslt",
        f"-I{pre}",
        f"-I{pre}/libxslt",
        f"-I{pre}/libexslt",
        "-DHAVE_CONFIG_H",
        "-D_REENTRANT",
        "-D__DARWIN_UNIX03",
        "-fPIC",
        "-c",
    ]
    # Reconstruct the provider root for ld64 re-exports. Only pinned runtime inputs.
    root = a.out / "sdk"
    for key in pins:
        dest = root / key[1:]
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.symlink_to(files[key])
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
        root,
        "-ignore_auto_link",
        "-fixup_chains",
        "-no_uuid",
        "-adhoc_codesign",
        "-undefined",
        "error",
        "--error-limit=0",
    ]

    def run(*cmd):
        sp.run(cmd, cwd=a.out, check=True)

    run(*cc, *sources)
    provider = a.out / Path(LIB).name
    run(
        *ld,
        "-dylib",
        "-install_name",
        LIB,
        "-compatibility_version",
        "3",
        "-current_version",
        "3.26",
        *sorted(p.stem + ".o" for p in sources),
        files[SYSTEM],
        files[XML],
        "-o",
        provider,
    )
    require("LibXslt", draw.digest(provider), XSLT_PIN)
    meta = draw.probe.macho.read(provider.read_bytes())
    require(
        "provider",
        (meta["id"], meta["signature"]["kind"], [d["name"] for d in meta["dylibs"]]),
        (LIB, "linker-signed", [SYSTEM, XML]),
    )
    run(*cc, HERE / "transform.c", "-o", "client.o")
    client = a.out / "client"
    args = [*ld, "-pagezero_size", "0x4000", "client.o"]
    expected = {
        "_xslt" + n
        for n in (
            "ApplyStylesheet",
            "ParseStylesheetDoc",
            "SaveResultToString",
            "FreeStylesheet",
        )
    }
    missing = sp.run(
        [*args, files[XML], files[SYSTEM], "-o", "omitted"],
        cwd=a.out,
        capture_output=True,
        text=True,
        check=False,
    )
    require(
        "omission",
        (
            missing.returncode != 0,
            set(re.findall(r"undefined symbol: (\S+)", missing.stderr)),
        ),
        (True, expected),
    )
    run(*args, provider, files[XML], files[SYSTEM], "-o", client)
    require(
        "client binds",
        {(n, w) for n, o, w in draw.probe.chained(client.read_bytes()) if o == 1},
        {(n, False) for n in expected},
    )
    pins[LIB] = {"s1": "0x118000000", "s2": "0x73b400000"}
    files[LIB] = str(provider)
    replay(a.tstart, a.kernel, a.out, "/bin/transform", client, pins, files)
    for slide in ("s1", "s2"):
        log = (a.out / slide / "serial.log").read_text()
        require(slide, log.count("start\nparsed\nstylesheet\nA|C|\nB|\ndone\n"), 1)


if __name__ == "__main__":
    main()
