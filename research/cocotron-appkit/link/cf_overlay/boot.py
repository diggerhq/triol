# SPDX-License-Identifier: Apache-2.0
"""Shared standalone signed replay for the Swift overlays."""

import subprocess as s
from concurrent.futures import ThreadPoolExecutor

from link.ui_draw import check as draw
from link.ui_draw.check import DYLD


def boot_logs(tstart, kernel, out, main, client, pins, files):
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
                cmd += [
                    "--image",
                    n + "=" + files[n],
                    "--slide",
                    n + "=" + pins[n][slide],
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
        return serial

    with ThreadPoolExecutor(2) as pool:
        return list(pool.map(boot, ["s1", "s2"]))


def replay(tstart, kernel, out, main, client, pins, files):
    logs = boot_logs(tstart, kernel, out, main, client, pins, files)
    for serial in logs:
        draw.require("exit", "C05 K EXIT status=37 " in serial, True)
    return logs
