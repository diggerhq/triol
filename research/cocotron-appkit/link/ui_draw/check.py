# SPDX-License-Identifier: Apache-2.0
"""Replay a signed Swift drawing callback with stock and two-submit AppKit."""

import argparse
import hashlib
import json
import os
import re
import shlex
import subprocess
import sys
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parents[1])]
from link.appkit import exports
from link.check import digest, probe
from link.strict import CF, OBJC, SYSTEM
from pixels import fnv, model, scanout

require = probe.require_equal
APP = "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit"
CORE = "/usr/lib/swift/libswiftCore.dylib"
DYLD = "/usr/lib/dyld"
MAIN = "/bin/viewprobe"
TARGET = "arm64-apple-macosx27.0"


def inputs(a):
    # Read file paths only. Never run the supplied startup command.
    args = json.loads(a.layout.read_text())
    paths = dict(
        value.split("=", 1)
        for i, value in enumerate(args)
        if i and args[i - 1] in ("--image", "--interp")
    )
    paths[CORE] = str(a.runtime / "install/lib/swift/libswiftCore.dylib")
    pins = json.loads((HERE / "images.json").read_text())
    for name, pin in pins.items():
        require(name, digest(Path(paths[name])), pin["sha256"])
    return pins, paths


def appkit(a, repeat, baseline):
    work = a.work / ("repeat" if repeat else "stock")
    flags = ["--two-submits"] if repeat else []
    subprocess.run(
        [sys.executable, "-IB", HERE.parent / "key_input.py", *flags, a.src, work],
        check=True,
    )
    sender = (
        a.repeat_src / "runtime/start/fixtures/xrgb.c"
        if repeat
        else HERE.parents[3] / "runtime/start/fixtures/xrgb.c"
    )
    if repeat:
        require(
            "674 sender",
            digest(sender),
            "cf7f03394b75c55c4800f47ef23110788c31f50cf488f6e2ecb7c73f71dda06b",
        )
    else:
        require(
            "stock backend",
            digest(work / "tirol_display.o"),
            "6aab6beeb1c3414ad821dd57f63af71b354b94fd701ac949469570536c5f9cdc",
        )
    subprocess.run(
        [
            "clang",
            "-target",
            "arm64-apple-macosx11",
            "-O2",
            "-ffreestanding",
            "-fno-stack-protector",
            "-fvisibility=hidden",
            *(["-DC05_REPEAT"] if repeat else []),
            "-c",
            sender,
            "-o",
            work / "xrgb.o",
        ],
        check=True,
    )
    link = shlex.split(a.link.read_text())
    require("linker", link[0], "ld64.lld")
    for name in ("tirol_display.o", "xrgb.o"):
        (pos,) = [i for i, arg in enumerate(link) if Path(arg).name == name]
        link[pos] = str(work / name)
    out = work / "AppKit"
    subprocess.run([*link, "-o", out], check=True, stderr=(work / "link.log").open("w"))
    if not repeat:
        require("stock AppKit", digest(out), digest(baseline))
    require("exports", exports(out), exports(baseline))
    require(
        "imports",
        Counter(probe.chained(out.read_bytes())),
        Counter(probe.chained(baseline.read_bytes())),
    )
    return out


def clients(
    a, providers, stock, *, sources=None, flags_extra=(), link_extra=(), driver=None
):
    tools = a.cache / "tc/usr/bin"
    res = a.runtime / "res"
    sdk = (
        a.src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    )
    frameworks = sdk / "System/Library/Frameworks"
    sub = frameworks / "CoreServices.framework/Frameworks"
    env = dict(os.environ, LD_LIBRARY_PATH=str(a.cache / "hostlibs"))
    obj = a.work / "Probe.o"
    subprocess.run(
        [
            tools / "swiftc",
            "-frontend",
            "-swift-version",
            "6",
            "-target",
            TARGET,
            "-sdk",
            sdk,
            "-resource-dir",
            res,
            "-disable-readonly-static-objects",
            "-module-cache-path",
            a.work / "cache",
            "-disable-implicit-string-processing-module-import",
            "-parse-as-library",
            "-enable-library-evolution",
            "-O",
            "-Xcc",
            f"-F{frameworks}",
            "-Xcc",
            f"-F{sub}",
            "-Xcc",
            "-fno-implicit-module-maps",
            "-Xcc",
            "-DTARGET_OS_WASI=0",
            "-Xcc",
            f"-fmodule-map-file={res}/shims/module.modulemap",
            "-Xcc",
            f"-fmodule-map-file={HERE}/module.modulemap",
            "-module-name",
            "ViewProbe",
            "-emit-object",
            *flags_extra,
            *(sources or [HERE / "Probe.swift"]),
            "-o",
            obj,
        ],
        env=env,
        check=True,
    )
    for name, flags in [("draw", []), ("stale", ["-DEXTRA_FLUSH"])]:
        if driver and name == "stale":
            continue
        main = a.work / (name + ".o")
        subprocess.run(
            [
                tools / "clang",
                "-target",
                TARGET,
                "-O2",
                "-isysroot",
                sdk,
                f"-F{sub}",
                "-fblocks",
                "-DDARLING",
                *flags,
                "-c",
                driver or HERE / "main.m",
                "-o",
                main,
            ],
            env=env,
            check=True,
        )
        subprocess.run(
            [
                "ld64.lld",
                "-arch",
                "arm64",
                "-platform_version",
                "macos",
                "27",
                "27",
                "-syslibroot",
                a.sdk,
                "-Z",
                "-ignore_auto_link",
                "-no_uuid",
                "-fixup_chains",
                "-adhoc_codesign",
                "-undefined",
                "error",
                "--error-limit=0",
                "-pagezero_size",
                "0x4000",
                main,
                obj,
                stock,
                *link_extra,
                *[providers[p] for p in (CORE, OBJC, SYSTEM, CF)],
                "-o",
                a.work / name,
            ],
            check=True,
        )


def run(a):
    pins, paths = inputs(a)
    a.work.mkdir()
    stock = appkit(a, False, Path(paths[APP]))
    repeat = appkit(a, True, stock)
    clients(a, paths, stock)
    colors = [model(False), model(True)]
    hashes = [fnv(raw) for raw in colors]
    require("reference frames", hashes, ["c6def2b7824fd20d", "346e7d008cb552cd"])

    replay(a, pins, paths, stock, repeat, colors)


def launch_command(a, pins, paths, slide, dest, client, backend, alt=False):
    cmd = [
        a.tstart,
        "--aliases",
        "--verify-signatures",
        "--large-store",
        "--main",
        MAIN,
        "--arg",
        MAIN,
    ]
    if alt:
        cmd += ["--arg", "alternate"]
    cmd += [
        "--interp",
        DYLD + "=" + paths[DYLD],
        "--interp-slide",
        pins[DYLD][slide],
        "--out",
        dest,
        "--image",
        MAIN + "=" + str(client),
        "--slide",
        MAIN + "=" + ("0x100000000" if slide == "s1" else "0x723400000"),
    ]
    for name, pin in pins.items():
        if name != DYLD:
            path = str(backend) if name == APP else paths[name]
            cmd += [
                "--image",
                name + "=" + path,
                "--slide",
                name + "=" + pin[slide],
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
    return cmd


def replay(a, pins, paths, stock, repeat, colors, modes=("repeat", "stale", "stock")):
    hashes = [fnv(raw) for raw in colors]

    def boot(case):
        mode, slide, alt = case
        label = f"{mode}-{slide}-{alt}"
        dest = a.work / label
        client = a.work / ("stale" if mode == "stale" else "draw")
        backend = stock if mode == "stock" else repeat
        kernel = a.stock_kernel if mode == "stock" else a.repeat_kernel
        cmd = launch_command(a, pins, paths, slide, dest, client, backend, alt)
        dest.with_suffix(".args").write_text(json.dumps(list(map(str, cmd))))
        with dest.with_suffix(".log").open("w") as log:
            subprocess.run(cmd, check=True, stdout=log, stderr=subprocess.STDOUT)
        scanout(dest, kernel)
        serial = (dest / "ramfb.log").read_text()
        require(
            label + " callbacks",
            re.findall(r"^(Swift\.draw|invalidated|displayed)$", serial, re.MULTILINE),
            ["Swift.draw", "invalidated", "Swift.draw", "displayed"],
        )
        require(label + " exit", re.findall(r"EXIT status=(\d+)", serial), ["37"])
        final = 1 - alt if mode == "repeat" else alt
        frames = re.findall(r"C05 FRAME surface=(\d+) hash=([0-9a-f]+)", serial)
        expected = [] if mode == "stock" else [("1", hashes[alt]), ("1", hashes[final])]
        require(label + " surface", frames, expected)
        if frames:
            require(
                label + " second submission before invalidation",
                serial.rindex("C05 FRAME") < serial.index("invalidated"),
                mode == "stale",
            )
        require(
            label + " scanout",
            re.findall(r"C05 DISPLAY mapped=1 hash=([0-9a-f]+)", serial),
            [hashes[final]],
        )
        magic, size, maximum, raw = (dest / "screen.ppm").read_bytes().split(b"\n", 3)
        require("QMP format", (magic, size, maximum), (b"P6", b"800 600", b"255"))
        require(label + " RGB", raw == colors[final], True)
        print("PASS", label, frames, hashes[final], flush=True)
        return label, {
            "serial": serial,
            "rgb": hashlib.sha256(raw).hexdigest(),
            "fixups": sum(
                json.loads((dest / "launch.json").read_text())["fixup_counts"]
            ),
        }

    cases = [(m, s, i) for m in modes for s in ("s1", "s2") for i in range(2)]
    with ThreadPoolExecutor(a.jobs) as pool:
        results = dict(pool.map(boot, cases))
    files = [
        a.tstart,
        a.stock_kernel,
        a.repeat_kernel,
        stock,
        repeat,
        a.work / "draw",
        a.work / "stale",
    ]
    (a.work / "proof.json").write_text(
        json.dumps(
            {"files": {str(p): digest(p) for p in files}, "results": results}, indent=2
        )
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in (
        "cache",
        "runtime",
        "src",
        "sdk",
        "layout",
        "link",
        "repeat_src",
        "tstart",
        "stock_kernel",
        "repeat_kernel",
        "work",
    ):
        p.add_argument(name, type=lambda x: Path(x).resolve())
    p.add_argument("--jobs", type=int, default=2)
    run(p.parse_args())
