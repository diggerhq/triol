# SPDX-License-Identifier: Apache-2.0
"""Run the Objective-C bridge alone on both signed AppKit layouts."""

import subprocess as s
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from types import SimpleNamespace

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here.parents[1]))
from link.ui_draw.check import APP, CF, DYLD, OBJC, SYSTEM, inputs

layout, runtime, headers, sdk, tstart, kernel, out = (
    Path(p).resolve() for p in sys.argv[1:]
)
pins, files = inputs(SimpleNamespace(layout=layout, runtime=runtime))
out.mkdir()
main = "/bin/imageprobe"
client = out / "client"
obj = out / "probe.o"
s.run(
    [
        "clang",
        "-target",
        "arm64-apple-macos27",
        "-O2",
        "-isysroot",
        headers,
        "-F"
        + str(headers / "System/Library/Frameworks/CoreServices.framework/Frameworks"),
        "-fblocks",
        "-DDARLING",
        "-c",
        here / "Probe.m",
        "-o",
        obj,
    ],
    check=True,
)
s.run(
    [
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
        "-pagezero_size",
        "0x4000",
        obj,
        *[
            files[n]
            for n in [
                APP,
                OBJC,
                SYSTEM,
                CF,
                "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation",
            ]
        ],
        "-o",
        client,
    ],
    check=True,
)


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
        if n != DYLD and "/swift/" not in n:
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
    for marker in (
        "bitmap round trip",
        "missing images rejected",
        "system plus resolved",
        "symbol coverage",
        "C05 K EXIT status=0 ",
    ):
        if marker not in serial:
            raise ValueError((slide, marker))
    rows = [
        bytes.fromhex(line[5:])
        for line in serial.splitlines()
        if line.startswith("RGBA ")
    ]
    if (
        not rows
        or not 0 < len(rows) <= 64
        or not 0 < len(rows[0]) <= 256
        or len(rows[0]) % 4
        or any(len(row) != len(rows[0]) for row in rows)
    ):
        raise ValueError("bad symbol capture")
    return bytes([len(rows[0]) // 4, len(rows)]) + b"".join(rows)


with ThreadPoolExecutor(2) as pool:
    first, second = pool.map(boot, ["s1", "s2"])
if first != second:
    raise ValueError("different symbol pixels")
(out / "plus.rgba").write_bytes(first)
