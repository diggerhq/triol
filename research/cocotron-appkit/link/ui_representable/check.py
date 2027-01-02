# SPDX-License-Identifier: Apache-2.0
"""Check measured representable descriptors and a standalone AppKit lifetime client."""

import argparse
import json
import os
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
LINK = HERE.parent
sys.path.insert(0, str(LINK.parent))
from link.appkit import exports
from link.check import digest, output, probe
from link.shortcuts.check import CORE, LIB
from link.strict import CF, CT, FD, OBJC, SYSTEM
from link.swiftui_combined.sdk import write_names

require = probe.require_equal
TARGET = "arm64-apple-macosx27.0"
APP = "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit"


def rows(image):
    return [
        s.split()
        for s in output("llvm-objdump", "--macho", "--dyld-info", image)
        if s.startswith("__")
    ]


def descriptors(thin, image, group):
    refs = {
        int(r[2], 16): r[-1]
        for r in rows(thin)
        if r[:2] == ["__DATA_CONST", "__const"] and r[4] == "bind" and r[-1] in group
    }
    symbols = {}
    for line in output("llvm-nm", "-ngU", image):
        fields = line.split()
        if len(fields) == 3 and fields[2] in group:
            symbols[fields[2]] = int(fields[0], 16)
    base = "_$s7SwiftUI19NSViewRepresentableMp"
    reqs = sorted((n for n in group if n.endswith(("Tb", "Tl", "Tq"))), key=symbols.get)
    require(
        "requirement offsets",
        [symbols[n] - symbols[base] for n in reqs],
        list(range(60, 172, 8)),
    )
    starts = [addr for addr, name in refs.items() if name == base]
    require("reference blocks", len(starts), 5)
    for start in starts:
        require(hex(start), [refs.get(start + 8 * i) for i in range(1, 15)], reqs)


def toolchain(a):
    sdk = (
        a.src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    )
    res = a.runtime / "res"
    frameworks = sdk / "System/Library/Frameworks"
    tools = a.cache / "tc/usr/bin"
    swift = [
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
        "-I",
        a.numeric,
        "-Xcc",
        f"-F{frameworks}",
        "-Xcc",
        f"-F{frameworks}/CoreServices.framework/Frameworks",
        "-Xcc",
        "-fno-implicit-module-maps",
        "-Xcc",
        "-DTARGET_OS_WASI=0",
    ]
    for directory in (
        res / "shims",
        a.color,
        LINK / "ui_font",
        LINK / "ui_animation",
        a.host,
    ):
        swift.extend(["-Xcc", f"-fmodule-map-file={directory}/module.modulemap"])
    ld = [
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
    ]
    return sdk, swift, ld


def lifecycle(a, sdk, swift, ld, env):
    # Separate executable. Never pass the diagnostic SwiftUI image to tstart.
    work = a.work / "life"
    work.mkdir()
    args = json.loads(a.layout.read_text())
    files = dict(
        v.split("=", 1)
        for i, v in enumerate(args)
        if i and args[i - 1] in ("--image", "--interp")
    )
    files[CORE] = str(a.runtime / "install/lib/swift/libswiftCore.dylib")
    pins = json.loads((a.draw / "images.json").read_text())
    for name, pin in pins.items():
        require(name, digest(Path(files[name])), pin["sha256"])
    subprocess.run(
        [
            *swift,
            "-module-name",
            "ViewProbe",
            "-emit-object",
            HERE / "Mount.swift",
            HERE / "Lifecycle.swift",
            "-o",
            "Probe.o",
        ],
        cwd=work,
        env=env,
        check=True,
    )
    subprocess.run(
        [
            a.cache / "tc/usr/bin/clang",
            "-target",
            TARGET,
            "-O2",
            "-isysroot",
            sdk,
            f"-F{sdk}/System/Library/Frameworks/CoreServices.framework/Frameworks",
            "-fblocks",
            "-DDARLING",
            "-c",
            HERE / "lifecycle.m",
            "-o",
            "main.o",
        ],
        cwd=work,
        env=env,
        check=True,
    )
    subprocess.run(
        [
            *ld,
            "-pagezero_size",
            "0x4000",
            "main.o",
            "Probe.o",
            *[files[k] for k in (APP, CORE, OBJC, SYSTEM, CF)],
            "-o",
            "client",
        ],
        cwd=work,
        check=True,
    )
    main = "/bin/viewprobe"
    dyld = "/usr/lib/dyld"
    for slide, offset in [("s1", "0x100000000"), ("s2", "0x723400000")]:
        dest = work / slide
        cmd = [
            a.tstart,
            "--aliases",
            "--verify-signatures",
            "--large-store",
            "--main",
            main,
            "--arg",
            main,
            "--interp",
            dyld + "=" + files[dyld],
            "--interp-slide",
            pins[dyld][slide],
            "--out",
            dest,
            "--image",
            main + "=" + str(work / "client"),
            "--slide",
            main + "=" + offset,
        ]
        for name, pin in pins.items():
            if name != dyld:
                cmd += [
                    "--image",
                    name + "=" + files[name],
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
        with dest.with_suffix(".log").open("w") as f:
            subprocess.run(cmd, check=True, stdout=f)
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
            a.kernel,
        ]
        for f, addr in [("launch.bin", "0x47fc0000"), ("ram.bin", "0x48000000")]:
            boot += ["-device", f"loader,file={dest / f},addr={addr},force-raw=on"]
        result = subprocess.run(
            boot, input="", capture_output=True, text=True, check=True, timeout=30
        )
        (dest / "serial.log").write_text(result.stdout)
        require(slide, re.findall(r"C05 K EXIT status=(\d+)", result.stdout), ["37"])
        print(
            "PASS",
            slide,
            "standalone AppKit lifetime",
            digest(work / "client"),
            flush=True,
        )


def run(a):
    require("Ghostty", digest(a.thin), probe.PIN["sha256"])
    data = a.thin.read_bytes()
    require("ordinal 22", probe.macho.read(data)["dylibs"][21]["name"], LIB)
    strong = {n for n, o, w in probe.chained(data) if o == 22 and not w}
    weak = {n for n, o, w in probe.chained(data) if o == 22 and w}
    group = set((HERE / "imports.txt").read_text().splitlines())
    api = a.host_output / "exports"
    require(
        "host exports",
        digest(api),
        "ac250472f22a57b9583948b3e9288611dbfe0bbed5732d252bdf0796ae39d304",
    )
    names = set(api.read_text().splitlines()) | group
    require(
        "demand",
        (len(strong), len(group), len(names & strong), len(names & weak)),
        (654, 27, 312, 2),
    )
    work = a.work
    work.mkdir()
    sdk, swift, ld = toolchain(a)
    env = dict(os.environ, LD_LIBRARY_PATH=str(a.cache / "hostlibs"))
    pins = json.loads((LINK / "ui_transaction/pins.json").read_text())
    pins.update(
        {
            "Objects.swift": "0aec1c9fd4f6872f9ab84d46f7d1dd7ea498e84763857ff9c5d5025b4be50a1a",
            "Host.swift": "f4184b3effb2966631d0c17ff2fab454f100900d6c829807bcb606747918110e",
            "Animation.swift": "86973f31d50a1bb0d6f217167f73148064fd5c5364bf92727b686ff1f7466d0a",
            "Combine": "f31be07b035ec74b75fd5e3f4b6b8c20e3efeb9fb779ca0f567bf66250e640f3",
        }
    )
    sources = [
        LINK / "ui_text/Text.swift",
        LINK / "ui_gradient/Gradient.swift",
        LINK / "ui_localized/Key.swift",
        LINK / "ui_values/Values.swift",
        LINK / "ui_environment/Environment.swift",
        a.transaction / "Animation.swift",
        a.direct / "Color.swift",
        a.direct / "Font.swift",
        LINK / "ui_binding_layout/BindingState.swift",
        a.host / "Host.swift",
        LINK / "ui_observation/Objects.swift",
        LINK / "ui_view/View.swift",
        LINK / "ui_structure/Structure.swift",
    ]
    objects = [a.base / n for n in ("Shortcuts.o", "Constants.o", "Values.o")]
    lib = a.runtime / "install/lib/swift"
    ids = [
        CORE,
        OBJC,
        SYSTEM,
        "/usr/lib/swift/libswiftCoreGraphics.dylib",
        APP,
        FD,
        CF,
        "/usr/lib/swift/libswift_Concurrency.dylib",
        CT,
        "/System/Library/Frameworks/Combine.framework/Versions/A/Combine",
    ]
    providers = [
        lib / Path(CORE).name,
        a.sdk / OBJC[1:],
        a.sdk / SYSTEM[1:],
        a.numeric / Path(ids[3]).name,
        a.sdk / APP[1:],
        a.sdk / FD[1:],
        a.sdk / CF[1:],
        lib / Path(ids[7]).name,
        a.sdk / CT[1:],
        a.combine,
    ]
    for p in [*objects, *providers, *sources]:
        require(p.name, digest(p), pins[p.name])
    # Rebuild all graph consumers after adding a platform leaf to the local sum type.
    view = LINK / "ui_view/View.swift"
    text = view.read_text()
    key = "        case group([Node])"
    require("graph insertion", text.count(key), 1)
    (work / "View.swift").write_text(
        text.replace(key, key + "\n        case platform(any MountedView)")
    )
    sources[sources.index(view)] = work / "View.swift"
    sources.extend([HERE / "Mount.swift", HERE / "Representable.swift"])
    flags = [
        *swift,
        "-I",
        a.observation,
        "-I",
        a.observation / "COpenCombineHelpers/include",
    ]
    for mode, out in [
        ("-emit-object", "Full.o"),
        ("-emit-module", "SwiftUI.swiftmodule"),
    ]:
        subprocess.run(
            [*flags, "-module-name", "SwiftUI", mode, *sources, "-o", out],
            cwd=work,
            env=env,
            check=True,
        )
    subprocess.run(
        [
            *flags,
            "-I",
            work,
            "-module-name",
            "Separate",
            "-emit-object",
            HERE / "Client.swift",
            "-o",
            "Client.o",
        ],
        cwd=work,
        env=env,
        check=True,
    )
    require(
        "client demand", set(output("llvm-nm", "-uj", work / "Client.o")) & group, group
    )
    write_names(work / "exports", names)
    image = work / "SwiftUI"
    subprocess.run(
        [
            *ld,
            "-dylib",
            "-compatibility_version",
            "1",
            "-current_version",
            "1",
            "-install_name",
            LIB,
            *objects,
            *providers[:-1],
            work / "Full.o",
            a.combine,
            "-exported_symbols_list",
            work / "exports",
            "-o",
            image,
        ],
        check=True,
    )
    require("exports", exports(image), names)
    descriptors(a.thin, image, group)
    meta = probe.macho.read(image.read_bytes())
    require(
        "image",
        (
            meta["id"],
            meta["subtype"],
            meta["filetype"],
            meta["fixups"],
            meta["signature"]["kind"],
        ),
        (LIB, "arm64", "dylib", "chained", "linker-signed"),
    )
    require(
        "loads",
        [(d["name"], d["kind"]) for d in meta["dylibs"]],
        [(n, "load") for n in ids],
    )
    bindings = probe.chained(image.read_bytes())
    require(
        "imports",
        (len(bindings), all(o > 0 and not w for _, o, w in bindings)),
        (280, True),
    )
    fixups = rows(image)
    require("fixups", Counter(r[4] for r in fixups), {"bind": 342, "rebase": 1018})
    require(
        "bind names",
        {r[-1] for r in fixups if r[4] == "bind"},
        {n for n, _, _ in bindings},
    )
    write_names(work / "remaining", strong - names)
    print(
        "PASS", digest(image), "312 strong, two weak, 342 strong remaining", flush=True
    )
    lifecycle(a, sdk, swift, ld, env)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in (
        "cache",
        "runtime",
        "src",
        "sdk",
        "thin",
        "numeric",
        "base",
        "direct",
        "transaction",
        "observation",
        "combine",
        "host_output",
        "layout",
        "tstart",
        "kernel",
        "work",
    ):
        p.add_argument(name, type=lambda x: Path(x).resolve())
    for name in ("color", "host", "draw"):
        p.add_argument(
            "--" + name, type=lambda x: Path(x).resolve(), default=LINK / ("ui_" + name)
        )
    run(p.parse_args())
