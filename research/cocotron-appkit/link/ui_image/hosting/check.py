# SPDX-License-Identifier: Apache-2.0
"""Host-only signed generic label preflight. Never emit launch artifacts."""

import hashlib
import json
import os
import subprocess as sp
import sys
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[4]
sys.path.insert(0, str(HERE.parents[2]))
from link.ui_draw import check as draw
from link.ui_image import check as image

button = image.button
require = button.require
CAP = "2c3d782a3b46fe481fe5fcd650c6c0146318b258"
OVERLAY = "523fe9a8b3eb1d4da211aae64d473188b1f07015b09f57d37e8bd1f3c25e3760"
FRAMES = "1a11022969b888cb82835f2d627e89557e26a05c"


def build_tools(work):
    # Only local path dependencies. Use the exact tested loader and frame inputs.
    def git(*args):
        return sp.check_output(["git", "-C", ROOT, *args])

    tree = work / "tree"
    tree.mkdir()
    paths = [
        "runtime/start",
        "runtime/plan",
        "runtime/linker",
        "kernel/memory",
        "kernel/codesign",
        "kernel/traps",
    ]
    sp.run(["tar", "-xC", tree], input=git("archive", CAP, *paths), check=True)
    source = git("show", FRAMES + ":runtime/start/src/bin/tstart.rs")
    require(
        "frame source",
        hashlib.sha256(source).hexdigest(),
        "96abd763094d8d3fe4afe175ee981ad51372d1e174a6a1300300f37a4422997b",
    )
    # Stop after K08 status publication, before descriptor construction or I/O.
    prefix = source.decode().split("    let mut d: Vec<u64> = vec![")[0]
    require("no output path", "std::fs::write" in prefix, False)
    bins = work / "tools/src/bin"
    bins.mkdir(parents=True)
    (bins / "verify.rs").write_text(
        prefix
        + """    println!("OK {} {} {} {} {} {}", pages.len(), l.program.images.len(),
        l.program.fixups.len(), l.store.1, l.handoff.1, status);
}
"""
    )
    (bins / "counts.rs").write_bytes((HERE / "counts.rs").read_bytes())
    manifest = work / "tools/Cargo.toml"
    manifest.write_text("""[workspace]
[package]
name="hosting-preflight"
version="0.1.0"
edition="2021"
[dependencies]
tirol-start={path="../tree/runtime/start"}
tirol-link-plan={path="../tree/runtime/plan"}
tirol-linker={path="../tree/runtime/linker"}
tirol-codesign={path="../tree/kernel/codesign"}
tirol-memory={path="../tree/kernel/memory"}
""")
    sp.run(
        [
            "cargo",
            "build",
            "--manifest-path",
            manifest,
            "--target-dir",
            work / "target",
            "--release",
            "--offline",
        ],
        check=True,
    )
    return work / "target/release"


def client(a, files):
    headers = a.layout.parent / (a.layout.name + "-headers")
    a.color = headers
    _, swift, ld = button.prior.toolchain(a)
    flags = [
        *swift,
        "-I",
        headers,
        "-Xcc",
        f"-fmodule-map-file={image.PRESENT}/module.modulemap",
        "-Xcc",
        f"-fmodule-map-file={image.stroke.raster_source()}/module.modulemap",
        "-I",
        a.observation,
        "-I",
        a.observation / "COpenCombineHelpers/include",
        "-I",
        a.layout,
    ]
    if button.digest(a.numeric / "libswiftCoreGraphics.dylib") == OVERLAY:
        flags.extend(
            [
                "-Xcc",
                f"-fmodule-map-file={HERE.parents[1]}/cgfloat_runtime/overlay.modulemap",
            ]
        )
    obj = a.work / "Client.o"
    sp.run(
        [
            *flags,
            "-module-name",
            "HostingClient",
            "-emit-object",
            HERE / "Client.swift",
            "-o",
            obj,
        ],
        cwd=a.work,
        env=dict(os.environ, LD_LIBRARY_PATH=str(a.cache / "hostlibs")),
        check=True,
    )
    demand = {
        s for s in button.output("llvm-nm", "-uj", obj) if s.startswith("_$s7SwiftUI")
    }
    require(
        "client imports", demand, set((HERE / "imports.txt").read_text().splitlines())
    )
    framework = a.layout / "SwiftUI"
    require(
        "measured exports",
        button.prior.exports(framework),
        set((a.layout / "exports").read_text().splitlines()),
    )
    main = a.work / "Client"
    sp.run(
        [
            *ld,
            "-pagezero_size",
            "0x4000",
            obj,
            framework,
            files[draw.CORE],
            files[draw.OBJC],
            files[draw.SYSTEM],
            "-o",
            main,
        ],
        check=True,
    )
    require(
        "framework bindings",
        {n for n, o, w in button.probe.chained(main.read_bytes()) if o == 1 and not w},
        demand,
    )
    return main


def run(a):
    a.work.mkdir()
    pins, files = draw.inputs(
        SimpleNamespace(layout=Path(os.environ["LAYOUT"]), runtime=a.runtime)
    )
    main = client(a, files)
    tools = build_tools(a.work)
    extra = {button.prior.LIB: a.layout / "SwiftUI"}
    graphics = "/usr/lib/swift/libswiftCoreGraphics.dylib"
    numeric = a.numeric / Path(graphics).name
    # Keep the original host-only receipt independently reproducible.
    plans = {
        OVERLAY: (301804, 4387, 69501848, 4243, 8651),
        "1303f94d5f005fbb4f05763d3b48d9d60334bf77a75b9559c58f93fce9a15350": (
            301724,
            4385,
            69473896,
            4241,
            8647,
        ),
        "9e1e5dfc24d515b99886d82b81677ea4478a98f375eef123155345c5c4d4d0f3": (
            301763,
            4386,
            69496840,
            4242,
            8649,
        ),
    }
    fixups, mapped, size, store, pages = plans[button.digest(numeric)]
    framework = extra[button.prior.LIB].read_bytes()
    loads = button.probe.macho.read(framework)["dylibs"]
    require(
        "numeric load",
        [i for i, d in enumerate(loads, 1) if d["name"] == graphics],
        [4],
    )
    descriptor = "_$s12CoreGraphics7CGFloatVMn"
    require(
        "numeric demand",
        [(n, w) for n, o, w in button.probe.chained(framework) if o == 4],
        [(descriptor, False)],
    )
    require("numeric provider", descriptor in button.prior.exports(numeric), True)
    extra[graphics] = numeric
    for name, path, sha in [
        (
            "/usr/lib/swift/libswift_Concurrency.dylib",
            a.runtime / "install/lib/swift/libswift_Concurrency.dylib",
            "fabe6c79c71b155a773cf6a2c8f4b75b2025fd46d524aaa8e607cae0eb14cd9a",
        ),
        (
            "/System/Library/Frameworks/Combine.framework/Versions/A/Combine",
            a.combine,
            "f31be07b035ec74b75fd5e3f4b6b8c20e3efeb9fb779ca0f567bf66250e640f3",
        ),
    ]:
        require(name, button.digest(path), sha)
        extra[name] = path
    for slide, base in [("s1", 0x100000000), ("s2", 0x723400000)]:
        rows = [("/bin/label", main, hex(base))]
        rows.extend(
            (n, p, hex(base + i * 0x4000000))
            for i, (n, p) in enumerate(extra.items(), 1)
        )
        rows.extend((n, files[n], pin[slide]) for n, pin in pins.items())
        counts = sp.check_output(
            [tools / "counts", *[v for row in rows for v in row]], text=True
        ).strip()
        require(
            "plan",
            counts,
            f"images=109 inits=48 fixups={fixups} cap=303104 unresolved_weak=0 "
            f"mapped={mapped} dyld=3 store_bytes={size} store_pages={store} total_pages={pages}",
        )
        unused = a.work / "unused"
        cmd = [
            tools / "verify",
            "--aliases",
            "--verify-signatures",
            "--large-store",
            "--main",
            "/bin/label",
            "--arg",
            "/bin/label",
            "--out",
            unused,
        ]
        for name, path, addr in rows:
            if name == draw.DYLD:
                cmd.extend(["--interp", f"{name}={path}", "--interp-slide", addr])
            else:
                cmd.extend(["--image", f"{name}={path}", "--slide", f"{name}={addr}"])
        if slide == "s2":
            cmd.extend(
                [
                    "--store-va",
                    "0xb00004000",
                    "--handoff-va",
                    "0xc00000000",
                    "--stack-top",
                    "0x7fffffffc000",
                ]
            )
        small = sp.run(cmd, capture_output=True, text=True, check=False)
        require(
            "8192 frames",
            (small.returncode, json.loads(small.stdout)["detail"]),
            (1, 'Memory { op: "store map", err: OutOfMemory }'),
        )
        result = sp.check_output([*cmd, "--extended-frames"], text=True).strip()
        require("9216 frames", result, f"OK {pages} 109 {fixups} {size} 8351 570556929")
        require("no launch output", unused.exists(), False)
        print("PASS", slide, counts, result, flush=True)


if __name__ == "__main__":
    run(button.arguments(__doc__))
