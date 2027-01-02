# SPDX-License-Identifier: Apache-2.0
"""Exercise button dispatch in the #726 graph, then inspect the installed ARM64 link."""

import argparse
import os
import subprocess
import sys
from collections import Counter, namedtuple
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.check import digest, output, probe
from link.ui_modifier import check as layout
from link.ui_representable import check as prior
from link.ui_routing import shims

require = probe.require_equal

# A measured import group beyond the named layers: its imports.txt, the
# optimized client's demand sources, support exports outside the measured
# count, and group names the client binds through support instead.
Group = namedtuple("Group", "name imports demand support drop")


def sources(a, work, target):
    src, pins = layout.sources(a, work, target)
    path = layout.HERE / "Layout.swift"
    require(
        "layout",
        digest(path),
        "2367913f6add591c0fd01ec3777bc48c1519e621ab61891e6097d1d373d41e20",
    )
    local = work / path.name
    code = path.read_text().replace(
        "    case flex(_FlexFrameLayout)",
        "    case flex(_FlexFrameLayout)\n    case buttonBackground(Color, ColorScheme)",
    )
    # Background uses the child's measured extent, never the outer proposal.
    code = code.replace(
        "            switch rule {",
        """            switch rule {
            case .buttonBackground(let color, let scheme):
                guard let part = measure(width, height),
                      let components = color.resolved(in: scheme) else { return nil }
                let background = Placement(node: .color(components), x: 0, y: 0,
                                           width: part.width, height: part.height)
                return Self(width: part.width, height: part.height, leaves: [background] + part.leaves)""",
    )
    local.write_text(code)
    src[src.index(path)] = local
    return [*src, HERE / "Button.swift"], pins


def native(a, extra=(), clients=(), prepare=sources, library_flags=(), module_flags=()):
    work = a.work / "linux"
    work.mkdir()
    src, _ = prepare(a, work, False)
    src.extend(extra)
    num = a.numeric / "linux"
    flags = [
        "swiftc",
        "-swift-version",
        "6",
        "-I",
        work,
        "-L",
        work,
        "-I",
        num,
        "-L",
        num,
        "-lCoreGraphics",
        *module_flags,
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
            *library_flags,
        ],
        cwd=work,
        check=True,
    )
    for client, files in [
        *clients,
        ("buttons", ["-parse-as-library", HERE / "Client.swift"]),
        ("layout", [layout.HERE / "Client.swift"]),
    ]:
        # A prepare() scratch directory must not take a client's output path.
        require(f"{client} output free", (work / client).exists(), False)
        subprocess.run(
            [*flags, "-lSwiftUI", *files, "-o", client], cwd=work, check=True
        )
        subprocess.run(
            [work / client],
            env=dict(os.environ, LD_LIBRARY_PATH=f"{work}:{num}"),
            check=True,
        )


def descriptors(thin, image, group):
    symbols = {}
    for line in output("llvm-nm", "-ngU", image):
        fields = line.split()
        if len(fields) == 3 and fields[2] in group:
            symbols[fields[2]] = int(fields[0], 16)
    base = "_$s7SwiftUI11ButtonStyleMp"
    requirements = sorted(
        (n for n in group if n.endswith(("Tn", "Tl", "Tq"))), key=symbols.get
    )
    require(
        "ButtonStyle offsets",
        [symbols[n] - symbols[base] for n in requirements],
        [36, 44, 52],
    )
    refs = {
        int(r[2], 16): r[-1]
        for r in prior.rows(thin)
        if r[:2] == ["__DATA_CONST", "__const"] and r[4] == "bind" and r[-1] in group
    }
    require(
        "ButtonStyle block",
        [refs.get(0x100F40440 + i * 8) for i in range(4)],
        [base, *requirements],
    )

    # The pinned caller supplies x8 at 0x1000fb624 and tests w0 at 0x1000fb668.
    lines = output("llvm-objdump", "-d", image)

    def instructions(suffix, count):
        (name,) = [n for n in group if n.endswith(suffix)]
        (idx,) = [i for i, line in enumerate(lines) if line.endswith("<" + name + ">:")]
        return [" ".join(line.split()[2:]) for line in lines[idx + 1 : idx + 1 + count]]

    require(
        "label indirect",
        instructions("V5labelAC5LabelVvg", 2),
        ["ldr x0, [x20]", "str x0, [x8]"],
    )
    require(
        "pressed bit",
        instructions("V9isPressedSbvg", 2),
        ["ldrb w0, [x20, #0x8]", "ret"],
    )


def negative(work, src, flags, run, group):
    # A concrete Body can keep the conformance descriptor in the library
    # while changing a separate client's reference to a direct witness table.
    wrong = work / "concrete"
    wrong.mkdir()
    source = src[-1].read_text()
    marker = "public var body: some View { content }"
    require("label mutation", source.count(marker), 1)
    changed = wrong / "Button.swift"
    changed.write_text(source.replace(marker, "public var body: AnyView { content }"))
    run(
        *flags,
        "-module-name",
        "SwiftUI",
        "-emit-module",
        *src[:-1],
        changed,
        "-o",
        wrong / "SwiftUI.swiftmodule",
    )
    run(
        *flags,
        "-module-name",
        "Separate",
        "-I",
        wrong,
        "-emit-object",
        HERE / "Client.swift",
        "-o",
        wrong / "Client.o",
    )
    needs = set(output("llvm-nm", "-uj", wrong / "Client.o"))
    prefix = "_$s7SwiftUI24ButtonStyleConfigurationV5LabelVAA4ViewAA"
    require("concrete body control", group - needs, {prefix + "Mc"})
    require("concrete witness", prefix + "WP" in needs, True)


def check_group(
    a,
    here,
    extra,
    export_hash,
    coverage,
    fixups,
    prepare=sources,
    flags_extra=(),
    linked_objects=(),
    libraries=(),
    external=(),
    keyboard=None,
    editor=None,
    scroll=None,
    access=None,
    layer=None,
    items=None,
    field=None,
    controls=None,
    effects=None,
    timeline=None,
    attributed=None,
    selection=None,
    transition=None,
    popover=None,
    foundation=None,
    groups=(),
):
    work = a.work
    work.mkdir()
    src, pins = prepare(a, work, True)
    src.extend(extra)
    _, swift, ld = prior.toolchain(a)
    flags = [
        *swift,
        *flags_extra,
        "-I",
        a.observation,
        "-I",
        a.observation / "COpenCombineHelpers/include",
    ]

    def run(*cmd):
        subprocess.run(
            cmd,
            cwd=work,
            check=True,
            env=dict(os.environ, LD_LIBRARY_PATH=str(a.cache / "hostlibs")),
        )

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
        here / "Client.swift",
        *([keyboard / "Commands.swift"] if keyboard else []),
        *([editor / "Consumer.swift"] if editor else []),
        *([access / "AccessDemand.swift"] if access else []),
        *([layer / "LayerDemand.swift"] if layer else []),
        *([items / "ItemsDemand.swift"] if items else []),
        *([field / "FieldDemand.swift"] if field else []),
        *([controls / "ControlsDemand.swift"] if controls else []),
        *([effects / "CompositingDemand.swift"] if effects else []),
        *([timeline / "TimelineDemand.swift"] if timeline else []),
        *([attributed / "AttributedDemand.swift"] if attributed else []),
        *([selection / "SelectionDemand.swift"] if selection else []),
        *([transition / "TransitionDemand.swift"] if transition else []),
        *([popover / "PopoverDemand.swift"] if popover else []),
        *[f for g in groups for f in g.demand],
        *([scroll / "Demand.swift"] if scroll else []),
        "-o",
        "Client.o",
    )
    require("Ghostty", digest(a.thin), probe.PIN["sha256"])
    data = a.thin.read_bytes()
    require("ordinal 22", probe.macho.read(data)["dylibs"][21]["name"], prior.LIB)
    strong = {n for n, o, w in probe.chained(data) if o == 22 and not w}
    weak = {n for n, o, w in probe.chained(data) if o == 22 and w}
    require(
        "prior exports",
        digest(a.layout / "exports"),
        export_hash,
    )
    group = layout.read(here / "imports.txt")
    if keyboard:
        group |= layout.read(keyboard / "imports.txt")
    if editor:
        group |= layout.read(editor / "imports.txt")
    if scroll:
        group |= layout.read(scroll / "imports.txt")
    if access:
        group |= layout.read(access / "imports.txt")
    if layer:
        group |= layout.read(layer / "imports.txt")
    if items:
        group |= layout.read(items / "imports.txt")
    if field:
        group |= layout.read(field / "imports.txt")
    if controls:
        group |= layout.read(controls / "imports.txt")
    if effects:
        group |= layout.read(effects / "imports.txt")
    if timeline:
        group |= layout.read(timeline / "imports.txt")
    if attributed:
        group |= layout.read(attributed / "imports.txt")
    if selection:
        group |= layout.read(selection / "imports.txt")
    if transition:
        group |= layout.read(transition / "imports.txt")
    if popover:
        group |= layout.read(popover / "imports.txt")
    for g in groups:
        group |= layout.read(g.imports)
    names = layout.read(a.layout / "exports") | group
    require(
        "coverage",
        (len(strong), len(group), len(names & strong), len(names & weak)),
        coverage,
    )
    if scroll:
        # The independent Swift client also needs the generic metadata accessor.
        accessor = "_$s7SwiftUI16ScrollViewReaderVMa"
        require("client-only accessor", accessor in strong | weak, False)
        require(
            "reader metadata",
            accessor in output("llvm-nm", "-uj", work / "Client.o"),
            True,
        )
        names.add(accessor)
    demand = group
    if access:
        # The executable binds the conformance descriptor. Swift 6 emits a
        # witness table reference for the independent existential conversion.
        conformance = "_$s7SwiftUI31AccessibilityAttachmentModifierVAA04ViewE0AA"
        support = {
            conformance + "WP",
            "_$s7SwiftUI19AccessibilityTraitsVMn",
            "_$s7SwiftUI26AccessibilityChildBehaviorVMn",
        }
        require(
            "accessibility support outside measured imports",
            support & (strong | weak),
            set(),
        )
        names |= support
        demand = (group - {conformance + "Mc"}) | support
    if layer:
        # Same existential rule for the hidden modifier, plus metadata the
        # separate client needs for stored fields and the opaque position.
        hidden = "_$s7SwiftUI15_HiddenModifierVAA04ViewD0AA"
        support = {
            hidden + "WP",
            "_$s7SwiftUI12ViewModifierMp",
            "_$s7SwiftUI14_OpacityEffectVN",
            "_$s7SwiftUI16_FixedSizeLayoutVN",
            "_$s7SwiftUI18_AspectRatioLayoutVN",
            "_$s7SwiftUI25_AllowsHitTestingModifierVN",
            "_$s7SwiftUI16_OverlayModifierVMa",
            "_$s7SwiftUI19_BackgroundModifierVMa",
            "_$s7SwiftUI4ViewPAAE8positionyQrSo7CGPointVFQOMQ",
        }
        require("layering support outside measured imports", support & (strong | weak), set())
        names |= support
        demand = (demand - {hidden + "Mc"}) | support
    if items:
        # Ghostty instantiates these generics from mangled names; the separate
        # client calls accessors, inlinable initializers and witness tables.
        support = {
            "_$s5Value7SwiftUI13_ViewTraitKeyPTl",
            "_$s7SwiftUI13_ViewTraitKeyTL",
            "_$s7SwiftUI14ZIndexTraitKeyVAA05_ViewdE0AAWP",
            "_$s7SwiftUI14ZIndexTraitKeyVMa",
            "_$s7SwiftUI21_TraitWritingModifierV5valueACyxG5ValueQz_tcfC",
            "_$s7SwiftUI21_TraitWritingModifierVMa",
            "_$s7SwiftUI6IDViewVMa",
            "_$s7SwiftUI6IDViewV_2idACyxq_Gx_q_tcfC",
            "_$s7SwiftUI6SpacerVAA4ViewAAWP",
            "_$s7SwiftUI6SpacerVN",
            "_$s7SwiftUI7DividerVAA4ViewAAWP",
            "_$s7SwiftUI7ForEachVMa",
            "_$s7SwiftUI7ForEachVyxq_q0_GAA4ViewA2aER0_rlMc",
            # zIndex and _trait emit into the client and call the generic modifier.
            "_$s7SwiftUI4ViewPAAE8modifieryAA15ModifiedContentVyxqd__Gqd__AA0C8ModifierRd__lF",
        }
        require("items support outside measured imports", support & (strong | weak), set())
        names |= support
        demand |= support
    if field:
        # Ghostty names TextField<Text> by mangled name; the consumer's stored field calls its accessor.
        support = {"_$s7SwiftUI9TextFieldVMa"}
        require("field support outside measured imports", support & (strong | weak), set())
        names |= support
        demand |= support
    if controls:
        # The consumer stores each control, so it calls their metadata accessors.
        # Link's URL parameter also needs URL metadata. Ghostty binds it strongly
        # from Foundation (ordinal 4); the strict client finds it in the URL.o
        # stand-in linked into SwiftUI, so SwiftUI must export it.
        url = "_$s10Foundation3URLVMa"
        require("Foundation ordinal 4", probe.macho.read(data)["dylibs"][3]["name"],
                "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation")
        require("Ghostty URL metadata", sorted((o, w) for n, o, w in probe.chained(data) if n == url), [(4, False)])
        support = {"_$s7SwiftUI6ToggleVMa", "_$s7SwiftUI4LinkVMa", "_$s7SwiftUI12ProgressViewVMa"}
        require("controls support outside measured imports", (support | {url}) & (strong | weak), set())
        # With a shared Foundation, URL comes from that provider, not SwiftUI.
        names |= support if foundation else support | {url}
        demand |= support | {url}
    if effects:
        # The consumer stores each effect. Frozen effects with known layout
        # bind direct metadata; the generic mask and the resilient BlendMode
        # field need accessors.
        support = {
            "_$s7SwiftUI11_MaskEffectVMa",
            "_$s7SwiftUI13_ShadowEffectVN",
            "_$s7SwiftUI15_RotationEffectVN",
            "_$s7SwiftUI16_BlendModeEffectVMa",
        }
        require("effects support outside measured imports", support & (strong | weak), set())
        names |= support
        demand |= support
    if timeline:
        # The consumer builds both timelines: the view's accessor, and the
        # every-minute schedule's metadata and conformance for the init.
        # Its content closures take Date. Ghostty binds Date's accessor and
        # descriptor strongly from Foundation (ordinal 4); as with URL, the
        # strict client finds them in the stand-in linked into SwiftUI.
        date = {"_$s10Foundation4DateVMa", "_$s10Foundation4DateVMn"}
        require("Ghostty Date metadata",
                sorted((n, o, w) for n, o, w in probe.chained(data) if n in date),
                sorted((n, 4, False) for n in date))
        support = {
            "_$s7SwiftUI12TimelineViewVMa",
            "_$s7SwiftUI27EveryMinuteTimelineScheduleVAA0eF0AAMc",
            "_$s7SwiftUI27EveryMinuteTimelineScheduleVN",
        }
        require("timeline support outside measured imports", (support | date) & (strong | weak), set())
        names |= support if foundation else support | date
        demand |= support | date
    if transition:
        # The optimized client also takes AnyTransition's descriptor and the
        # trait key's accessor and _ViewTraitKey conformance (ui_transition).
        support = {
            "_$s7SwiftUI13AnyTransitionVMn",
            "_$s7SwiftUI18TransitionTraitKeyVAA05_ViewdE0AAWP",
            "_$s7SwiftUI18TransitionTraitKeyVMa",
        }
        require("transition support outside measured imports", support & (strong | weak), set())
        names |= support
        demand |= support
    if popover:
        # The optimized client takes Edge's descriptor for arrowEdge (SDK replay).
        support = {"_$s7SwiftUI4EdgeOMn"}
        require("popover support outside measured imports", support & (strong | weak), set())
        names |= support
        demand |= support
    for g in groups:
        require(f"{g.name} support outside measured imports", g.support & (strong | weak), set())
        require(f"{g.name} replaced demand in its group", g.drop <= group, True)
        names |= g.support
        demand = (demand - g.drop) | g.support
    layout.write_names(work / "exports", names)
    ids = [
        prior.CORE,
        layout.OBJC,
        layout.SYSTEM,
        "/usr/lib/swift/libswiftCoreGraphics.dylib",
        prior.APP,
        prior.FD,
        layout.CF,
        "/usr/lib/swift/libswift_Concurrency.dylib",
        layout.CT,
        "/System/Library/Frameworks/Combine.framework/Versions/A/Combine",
    ]
    providers = [a.sdk / n[1:] for n in ids]
    for i in (0, 7):
        providers[i] = a.runtime / "install/lib/swift" / Path(ids[i]).name
    providers[3] = a.numeric / Path(ids[3]).name
    providers[9] = a.combine
    objects = [] if keyboard else [a.base / "Shortcuts.o", a.base / "Constants.o"]
    if foundation:
        # The shared Foundation (#857 build) replaces the SDK stub. It is a
        # scratch result, so it is checked by install name and by its own
        # direct definitions of every Foundation name the client demands.
        providers[5] = foundation
        require("shared Foundation install name", probe.macho.read(foundation.read_bytes())["id"], prior.FD)
        direct = prior.exports(foundation)
        require("shared Foundation definitions", sorted(n for n in demand if shims.foundation_owned(n) and n not in direct), [])
        # Everything the client takes from Foundation, such as AttributedString
        # for the attributed Text, is defined there and not in SwiftUI. SwiftUI's
        # own AttributeScopes extension keys stay SwiftUI's.
        taken = {n for n in output("llvm-nm", "-uj", work / "Client.o") if shims.foundation_owned(n)}
        require("client Foundation names defined there", sorted(taken - direct), [])
    for p in [*providers, *objects]:
        if p != foundation:
            require(p.name, digest(p), pins[p.name])
    for install_name, sha in libraries:
        ids.append(install_name)
        provider = a.sdk / install_name[1:]
        require(install_name, digest(provider), sha)
        providers.append(provider)
    for install_name, provider, sha in external:
        require(install_name, digest(provider), sha)
        ids.append(install_name)
        providers.append(provider)
    objects.extend(linked_objects)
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
        *providers[:9],
        "Full.o",
        *providers[9:],
        "-exported_symbols_list",
        "exports",
        "-o",
        image,
    )
    require("exports", prior.exports(image), names)
    if timeline and not foundation:
        # Negative control for the strict client: the same image without the
        # stand-in's Date exports.
        layout.write_names(work / "exports-nodate", names - date)
        run(*ld, "-dylib", "-install_name", prior.LIB, "-compatibility_version", "1",
            "-current_version", "1", *objects, *providers[:9], "Full.o", *providers[9:],
            "-exported_symbols_list", "exports-nodate", "-o", work / "NoDate")
        require("exports without Date", prior.exports(work / "NoDate"), names - date)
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
    require("names", {r[-1] for r in rows if r[4] == "bind"}, {n for n, _, _ in binds})
    layout.write_names(work / "remaining", strong - names)
    print(digest(image), len(binds), Counter(r[4] for r in rows), flush=True)
    if fixups is None:
        # A new group is first linked by the ARM64 replay, which pins these.
        print("UNPINNED fixup counts", len(binds), dict(Counter(r[4] for r in rows)), flush=True)
    else:
        require(
            "fixup counts",
            (len(binds), Counter(r[4] for r in rows)),
            fixups,
        )
    require(
        "separate client imports",
        set(output("llvm-nm", "-uj", work / "Client.o")) & demand,
        demand,
    )
    run(*ld, "-dylib", *objects, *providers, "Full.o", "Client.o", "-o", "Consumer")
    require(
        "consumer strong",
        all(
            o > 0 and not w
            for _, o, w in probe.chained((work / "Consumer").read_bytes())
        ),
        True,
    )
    return image, demand, src, flags, run


def build(a):
    image, group, src, flags, run = check_group(
        a,
        HERE,
        (),
        "8e8571c98bd45a56d2a6f9e4c5e1daf28098cb4d1a97f147fdd041f1ef063488",
        (654, 26, 367, 2),
        (284, {"bind": 357, "rebase": 1476}),
    )
    descriptors(a.thin, image, group)
    negative(a.work, src, flags, run, group)
    native(a)
    print(
        "PASS 26 new, 367 strong, 2 weak, 287 remaining. Concrete label control rejected."
    )


def arguments(description):
    parser = argparse.ArgumentParser(description=description)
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
        "color",
        "host",
        "layout",
        "work",
    ]:
        parser.add_argument(key, type=lambda s: Path(s).resolve())
    return parser.parse_args()


if __name__ == "__main__":
    build(arguments(__doc__))
