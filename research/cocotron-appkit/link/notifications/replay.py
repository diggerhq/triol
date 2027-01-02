# SPDX-License-Identifier: Apache-2.0
"""Replay the standalone notification client with the signed draw layout."""

import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.ui_draw import check as draw

layout, runtime, start, kernel, work = map(Path, sys.argv[1:])
pins, paths = draw.inputs(SimpleNamespace(layout=layout, runtime=runtime))
name = "/System/Library/Frameworks/UserNotifications.framework/Versions/A/UserNotifications"
pins[name] = {"s1": "0x110000000", "s2": "0x733400000"}
paths[name] = str(work / "UserNotifications")


def run(slide):
    dest = work / slide
    main = "/bin/notifications"
    cmd = [
        start,
        "--aliases",
        "--verify-signatures",
        "--large-store",
        "--main",
        main,
        "--arg",
        main,
        "--interp",
        draw.DYLD + "=" + paths[draw.DYLD],
        "--interp-slide",
        pins[draw.DYLD][slide],
        "--out",
        dest,
        "--image",
        main + "=" + str(work / "client"),
        "--slide",
        main + "=" + ("0x100000000" if slide == "s1" else "0x723400000"),
    ]
    for lib, pin in pins.items():
        if lib != draw.DYLD:
            cmd += [
                "--image",
                lib + "=" + paths[lib],
                "--slide",
                lib + "=" + pin[slide],
            ]
    if slide == "s2":
        cmd += [
            "--store-va",
            "0xb00004000",
            "--handoff-va",
            "0xc00000000",
            "--stack-top",
            "0x7fffffffc000",
        ]
    with dest.with_suffix(".log").open("w") as log:
        subprocess.run(cmd, stdout=log, check=True)
    cmd = [
        "qemu-system-aarch64",
        "-accel",
        "tcg",
        "-M",
        "virt",
        "-cpu",
        "max",
        "-m",
        "512",
        "-nographic",
        "-monitor",
        "none",
        "-serial",
        "stdio",
        "-nic",
        "none",
        "-kernel",
        kernel,
    ]
    for f, addr in [("launch.bin", 0x47FC0000), ("ram.bin", 0x48000000)]:
        cmd += ["-device", f"loader,file={dest / f},addr={addr:#x},force-raw=on"]
    serial = dest / "serial.log"
    with serial.open("w") as log:
        subprocess.run(cmd, stdout=log, check=True, timeout=45)
    draw.require(slide, re.findall(r"EXIT status=(\d+)", serial.read_text()), ["37"])
    print("PASS", slide, flush=True)


with ThreadPoolExecutor(2) as pool:
    list(pool.map(run, ["s1", "s2"]))
