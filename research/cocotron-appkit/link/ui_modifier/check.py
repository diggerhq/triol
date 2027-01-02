# SPDX-License-Identifier: Apache-2.0
"""Host layout execution and strict installed ARM64 replay on #725 inputs."""

import argparse
import json
import os
import subprocess
import sys
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
LINK = HERE.parent
sys.path.insert(0, str(LINK.parent))
from link.check import digest, output, probe
from link.strict import CF, CT, OBJC, SYSTEM
from link.swiftui_combined.sdk import write_names
from link.ui_representable import check as prior
from link.ui_view.check import witnesses

require = probe.require_equal


def read(file):
    return set(file.read_text().splitlines())


def sources(a, work, target):
    graph = LINK / "ui_view/View.swift"
    pins = json.loads((LINK / "ui_transaction/pins.json").read_text())
    pins.update(
        {
            "Animation.swift": "86973f31d50a1bb0d6f217167f73148064fd5c5364bf92727b686ff1f7466d0a",
            "Objects.swift": "0aec1c9fd4f6872f9ab84d46f7d1dd7ea498e84763857ff9c5d5025b4be50a1a",
            "Host.swift": "f4184b3effb2966631d0c17ff2fab454f100900d6c829807bcb606747918110e",
            "Mount.swift": "164e0ebb23d5aa50c1d751da91c6b09dccf20e08864243ab4f7af086f571a562",
            "Representable.swift": "61662faff8614f9c5db5c027be37af858cbacfc44a774b613ab249fad0e6f936",
            "Combine": "f31be07b035ec74b75fd5e3f4b6b8c20e3efeb9fb779ca0f567bf66250e640f3",
        }
    )
    src = [
        LINK / path
        for path in (
            "ui_text/Text.swift",
            "ui_gradient/Gradient.swift",
            "ui_localized/Key.swift",
            "ui_values/Values.swift",
            "ui_environment/Environment.swift",
            "ui_binding_layout/BindingState.swift",
            "ui_structure/Structure.swift",
        )
    ]
    src.extend(
        [
            a.direct / "Color.swift",
            a.direct / "Font.swift",
            a.transaction / "Animation.swift",
        ]
    )
    if target:
        src.extend(
            [
                a.host / "Host.swift",
                LINK / "ui_observation/Objects.swift",
                prior.HERE / "Mount.swift",
                prior.HERE / "Representable.swift",
            ]
        )
    for path in [graph, *src]:
        require(path.name, digest(path), pins[path.name])
    key = "case group([Node])"
    extra = "\n        case layout(Geometry, [Node])"
    if target:
        extra += "\n        case platform(any MountedView)"
    graph_copy = work / "View.swift"
    graph_copy.write_text(
        graph.read_text().replace(key, key + extra).replace("fileprivate ", "internal ")
    )
    return [
        *src,
        graph_copy,
        *(
            HERE / name
            for name in (
                "Guides.swift",
                "Layout.swift",
                "Stacks.swift",
                "Modifier.swift",
            )
        ),
    ], pins


def native(a):
    local = a.work / "linux"
    local.mkdir()
    src, _ = sources(a, local, False)
    numeric = a.numeric / "linux"
    flags = [
        "swiftc",
        "-swift-version",
        "6",
        "-I",
        local,
        "-L",
        local,
        "-I",
        numeric,
        "-L",
        numeric,
        "-lCoreGraphics",
    ]
    subprocess.run(
        [
            *flags,
            "-enable-library-evolution",
            "-emit-module",
            "-emit-library",
            "-module-name",
            "SwiftUI",
            *src,
            "-o",
            "libSwiftUI.so",
        ],
        cwd=local,
        check=True,
    )
    subprocess.run(
        [*flags, "-lSwiftUI", HERE / "Client.swift", "-o", "client"],
        cwd=local,
        check=True,
    )
    subprocess.run(
        [local / "client"],
        env=dict(os.environ, LD_LIBRARY_PATH=f"{local}:{numeric}"),
        check=True,
    )


def inspect(image, group):
    symbols = {}
    for line in output("llvm-nm", "-n", image):
        fields = line.split(maxsplit=2)
        if len(fields) == 3:
            symbols[fields[2]] = int(fields[0], 16)
    offsets = {
        int(r[2], 16): int(r[-1], 16) for r in prior.rows(image) if r[4] == "rebase"
    }
    tables = [n for n in group if n.endswith("WP")]
    (generic,) = [n for n in group if "ModifiedContent" in n and n.endswith("Mc")]
    tables.append(generic[:-2] + "Wp")
    require("tables", len(tables), 5)
    order = []
    for table in tables:
        prefix = table[:-2]
        slots = [offsets[symbols[table] + i * 8] for i in range(7)]
        require("conformance", slots[0], symbols[prefix + "Mc"])
        (assoc,) = [
            v
            for k, v in symbols.items()
            if k.startswith("_associated conformance " + prefix[3:])
        ]
        require(
            "associated type",
            slots[1:3],
            [assoc + 1, symbols["_symbolic _____ s5NeverO"] + 1],
        )
        methods = []
        for address in slots[3:]:
            (target,) = [
                k
                for k, v in symbols.items()
                if v == address
                and k.startswith(prefix.removesuffix("AA"))
                and k.endswith("TW")
            ]
            (kind,) = [
                key
                for key in (
                    "04view",
                    "4List",
                    "14_viewListCount",
                    "4body4Body",
                    "08modifier",
                    "4body7content",
                )
                if key in target
            ]
            methods.append(kind)
        if table.endswith("Wp"):
            require(
                "modified View",
                methods,
                ["04view", "4List", "14_viewListCount", "4body4Body"],
            )
        else:
            order.append(methods)
    base = symbols["_$s7SwiftUI12ViewModifierMp"]
    reqs = sorted(
        (v - base, k)
        for k, v in symbols.items()
        if "12ViewModifierP" in k and k.endswith(("Tn", "Tl", "Tq"))
    )
    require("descriptor offsets", [v for v, k in reqs], list(range(36, 84, 8)))
    require("associated requirements", [k[-2:] for _, k in reqs[:2]], ["Tn", "Tl"])
    for methods in order:
        for (_, name), method in zip(reqs[2:], methods, strict=True):
            require("descriptor/table agreement", method in name, True)
    return order


def build(a):
    work = a.work
    work.mkdir()
    native(a)
    src, pins = sources(a, work, True)
    _, swift, ld = prior.toolchain(a)
    env = dict(os.environ, LD_LIBRARY_PATH=str(a.cache / "hostlibs"))

    def run(*cmd):
        subprocess.run(cmd, cwd=work, env=env, check=True)

    flags = [
        *swift,
        "-I",
        a.observation,
        "-I",
        a.observation / "COpenCombineHelpers/include",
    ]
    for mode, name in [
        ("-emit-module", "SwiftUI.swiftmodule"),
        ("-emit-object", "Full.o"),
    ]:
        run(*flags, "-module-name", "SwiftUI", mode, *src, "-o", name)
    run(
        *flags,
        "-module-name",
        "Separate",
        "-I",
        work,
        "-emit-object",
        HERE / "Mixed.swift",
        "-o",
        "Mixed.o",
    )
    lib = a.runtime / "install/lib/swift"
    ids = [
        prior.CORE,
        OBJC,
        SYSTEM,
        "/usr/lib/swift/libswiftCoreGraphics.dylib",
        prior.APP,
        prior.FD,
        CF,
        "/usr/lib/swift/libswift_Concurrency.dylib",
        CT,
        "/System/Library/Frameworks/Combine.framework/Versions/A/Combine",
    ]
    providers = [a.sdk / n[1:] for n in ids]
    for i in [0, 7]:
        providers[i] = lib / Path(ids[i]).name
    providers[3] = a.numeric / Path(ids[3]).name
    providers[-1] = a.combine
    objects = [a.base / "Shortcuts.o", a.base / "Constants.o"]
    for p in [*providers, *objects]:
        require(p.name, digest(p), pins[p.name])
    require(
        "prior",
        digest(a.previous / "exports"),
        "5ca36a89c80c222d7ca1899f7107d5611d9be582263fafcbf1fd31aac108c266",
    )
    require("Ghostty", digest(a.thin), probe.PIN["sha256"])
    data = a.thin.read_bytes()
    require("ordinal", probe.macho.read(data)["dylibs"][21]["name"], prior.LIB)
    strong = {n for n, o, w in probe.chained(data) if o == 22 and not w}
    weak = {n for n, o, w in probe.chained(data) if o == 22 and w}
    group = read(HERE / "imports.txt")
    names = read(a.previous / "exports") | group
    require(
        "coverage",
        (len(strong), len(group), len(names & strong), len(names & weak)),
        (654, 29, 341, 2),
    )
    write_names(work / "exports", names)
    image = work / "SwiftUI"
    run(
        *ld,
        "-dylib",
        "-install_name",
        prior.LIB,
        "-compatibility_version",
        "1",
        "-current_version",
        "1",
        *objects,
        *providers[:-1],
        "Full.o",
        a.combine,
        "-exported_symbols_list",
        "exports",
        "-o",
        image,
    )
    mixed = set(output("llvm-nm", "-uj", work / "Mixed.o"))
    require(
        "mixed consumption",
        {
            "_OBJC_CLASS_$_NSView",
            "_$s7SwiftUI6HStackVMn",
            "_$s7SwiftUI4TextVAA4ViewAAWP",
        }
        <= mixed,
        True,
    )
    run(*ld, "-dylib", *objects, *providers, "Full.o", "Mixed.o", "-o", "Mixed")
    require(
        "mixed strong",
        all(
            o > 0 and not w for _, o, w in probe.chained((work / "Mixed").read_bytes())
        ),
        True,
    )
    write_names(work / "remaining", strong - names)
    require("exports", prior.exports(image), names)
    # The pinned caller passes the optional widths and alignment in x0..x5.
    # Its destination is at +32 after Text and it copies three 16-byte chunks.
    (frame,) = [n for n in group if "12_FrameLayoutV5width" in n]
    lines = output("llvm-objdump", "-d", image)
    (start,) = [i for i, line in enumerate(lines) if line.endswith("<" + frame + ">:")]
    require(
        "frame result stores",
        [" ".join(line.split()[2:]) for line in lines[start + 1 : start + 6]],
        [
            "str x0, [x8]",
            "strb w1, [x8, #0x8]",
            "str x2, [x8, #0x10]",
            "strb w3, [x8, #0x18]",
            "stp x4, x5, [x8, #0x20]",
        ],
    )
    meta = probe.macho.read(image.read_bytes())
    require(
        "image",
        (meta["id"], meta["subtype"], meta["fixups"], meta["signature"]["kind"]),
        (prior.LIB, "arm64", "chained", "linker-signed"),
    )
    require(
        "loads",
        [(d["name"], d["kind"]) for d in meta["dylibs"]],
        [(n, "load") for n in ids],
    )
    binds = probe.chained(image.read_bytes())
    require("strong", all(o > 0 and not w for _, o, w in binds), True)
    rows = prior.rows(image)
    require("binds", {r[-1] for r in rows if r[4] == "bind"}, {n for n, _, _ in binds})
    print(digest(image), len(binds), Counter(r[4] for r in rows), flush=True)
    witnesses(a.thin, image, rows, read(LINK / "ui_view/imports.txt"))
    prior.descriptors(a.thin, image, read(prior.HERE / "imports.txt"))

    require(
        "fixup counts",
        (len(binds), Counter(r[4] for r in rows)),
        (283, {"bind": 347, "rebase": 1311}),
    )
    expected = ["08modifier", "4List", "14_viewListCount", "4body7content"]
    require("modifier order", inspect(image, group), [expected] * 4)
    # Recompile a changed declaration, holding the export list fixed.
    text = src[-1].read_text()
    i = text.index("    static func _makeView(")
    j = text.index("    static func _makeViewList(")
    k = text.index("    static func _viewListCount(")
    alt = work / "Modifier.swift"
    alt.write_text(text[:i] + text[j:k] + text[i:j] + text[k:])
    run(
        *flags,
        "-module-name",
        "SwiftUI",
        "-emit-object",
        *src[:-1],
        alt,
        "-o",
        "Swapped.o",
    )
    run(
        *ld,
        "-dylib",
        "-install_name",
        prior.LIB,
        "-compatibility_version",
        "1",
        "-current_version",
        "1",
        *objects,
        *providers[:-1],
        "Swapped.o",
        a.combine,
        "-exported_symbols_list",
        "exports",
        "-o",
        "Swapped",
    )
    require("swapped exports", prior.exports(work / "Swapped"), names)
    require(
        "swapped control",
        inspect(work / "Swapped", group),
        [[expected[1], expected[0], *expected[2:]]] * 4,
    )
    print(
        "PASS 341 strong, 2 weak, 313 remaining. Mixed linked. All four modifier tables detected the swap."
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in [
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
        "previous",
        "color",
        "host",
        "work",
    ]:
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    build(parser.parse_args())
