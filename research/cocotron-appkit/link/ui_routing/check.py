# SPDX-License-Identifier: Apache-2.0
"""Check the routing additions on top of the image renderer. Host only."""

import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.ui_image import check as image
from link.ui_routing import shims

button = image.button
require = button.require
uti = Path(os.environ["UTI_OUTPUT"]).resolve()
# FOUNDATION_OUTPUT is the OUT of #857's shared build (OUT/Foundation and
# OUT/Foundation.swiftmodule). FOUNDATION_INCLUDES lists, with the path
# separator, the Clang module directories that module needs, such as
# swift_url (TirolURLInterop) and swift_date/interop. When set, SwiftUI compiles and
# links against that Foundation and no stand-in is built.
shared = Path(os.environ["FOUNDATION_OUTPUT"]).resolve() if os.environ.get("FOUNDATION_OUTPUT") else None
includes = [Path(d).resolve() for d in os.environ.get("FOUNDATION_INCLUDES", "").split(os.pathsep) if d]
# Ghostty's remaining import groups, each on top of --popover, with their
# measured import counts. --ghostty selects all of them.
GROUPS = {"--task": ("ui_task", 6), "--mono": ("ui_mono", 2), "--hover": ("ui_hover", 5),
          "--values": ("ui_value_animation", 4), "--safe-area": ("ui_safe_area", 5),
          "--lifecycle": ("ui_lifecycle", 6)}
chosen = {flag: HERE.parent / d for flag, (d, _) in GROUPS.items() if flag in sys.argv or "--ghostty" in sys.argv}
task, mono, hover, values, safe, lifecycle = (chosen.get(f) for f in GROUPS)
popover = HERE.parent / "ui_popover" if chosen or "--popover" in sys.argv else None
transition = HERE.parent / "ui_transition" if popover or "--transition" in sys.argv else None
selection = HERE.parent / "ui_selection" if transition or "--selection" in sys.argv else None
attributed = HERE.parent / "ui_attributed" if selection or "--attributed" in sys.argv else None
timeline = HERE.parent / "ui_timeline" if attributed or "--timeline" in sys.argv else None
effects = HERE.parent / "ui_effects" if timeline or "--effects" in sys.argv else None
controls = HERE.parent / "ui_controls" if effects or "--controls" in sys.argv else None
field = HERE.parent / "ui_field" if controls or "--field" in sys.argv else None
items = HERE.parent / "ui_items" if field or "--items" in sys.argv else None
layer = HERE.parent / "ui_layering" if items or "--layering" in sys.argv else None
access = HERE.parent / "ui_accessibility" if layer or "--accessibility" in sys.argv else None
scroll = HERE.parent / "ui_scroll" if access or "--scroll" in sys.argv else None
editor = HERE.parent / "ui_editor" if scroll or "--editor" in sys.argv else None
keyboard = HERE.parent / "ui_keyboard" if editor or "--keyboard" in sys.argv else None
for option in (*GROUPS, "--ghostty", "--popover", "--transition", "--selection", "--attributed", "--timeline", "--effects", "--controls", "--field", "--items", "--layering", "--accessibility", "--scroll", "--keyboard", "--editor"):
    if option in sys.argv:
        sys.argv.remove(option)
a = button.arguments(__doc__)
host = a.work.parent / (a.work.name + "-headers")
host.mkdir()
old = a.layout.parent / (a.layout.name + "-headers")
for n, sha in {
    "module.modulemap": "55700f29fb8e02a2f6758a22e278076a178c9f972a8afe9d3a38313120f118f8",
    "ColorKit.h": "cbf2d2cb9e2829911d550666e81728f3ad95b98936660b6e584485ec5e0676db",
    "Bridge.h": "be03e6c70b26dd9a58d5939f6137a6843ca24f41907e2bee80392d6179acdcf8",
}.items():
    require(n, button.digest(old / n), sha)
    (host / n).write_bytes((old / n).read_bytes())
(host / "Routing.h").write_bytes((HERE / "Routing.h").read_bytes())
with (host / "ColorKit.h").open("a") as f:
    f.write('\n#import "Routing.h"\n')
interop = (HERE.parent / "uti/Interop.h").read_text()
(host / "UT.h").write_text(
    "#import <objc/NSObject.h>\n@class NSString;\n#pragma clang assume_nonnull begin\n"
    + interop[interop.index("@interface UTType") :]
)
(host / "UT.modulemap").write_text('module TirolUTInterop { header "UT.h" export * }\n')
a.color = host
headers, swift, ld = button.prior.toolchain(a)
swift[swift.index("-module-cache-path") + 1] = host / "cache"
raster = image.stroke.raster_source()
image.compile_raster(headers, host, raster)
image.compile_present(headers, host)
image.bridge.build(a.cache, a.runtime, headers, host)
flags = [
    "-I",
    host,
    "-I",
    uti,
    "-Xcc",
    f"-fmodule-map-file={host}/UT.modulemap",
    "-Xcc",
    f"-fmodule-map-file={image.PRESENT}/module.modulemap",
    "-Xcc",
    f"-fmodule-map-file={raster}/module.modulemap",
]
if values:
    # Log.runtimeIssuesLog is an os_log_t from swift_os/Bridge.h, for SwiftUI
    # and its clients alike. Its Darwin provider is libSystem's libsystem_trace.
    flags.extend(["-Xcc", f"-fmodule-map-file={values / 'RuntimeLog.modulemap'}"])
if attributed and not shared:
    # AttributedString comes from the shared Foundation (#869); a stand-in
    # would be a second definition of it.
    sys.exit("--attributed needs FOUNDATION_OUTPUT")
if shared:
    require("shared Foundation module", (shared / "Foundation.swiftmodule").exists(), True)
    flags.extend(["-I", shared])
    # The interop modules redeclare NSString, NSURL and the rest for #857's
    # minimal sysroot; here they are rebuilt on the SDK's Foundation (shims.py).
    flags.extend(shims.flags(shims.build(includes, host / "shims")))
for mode, name in [] if shared else [
    ("-emit-object", "URL.o"),
    ("-emit-module", "Foundation.swiftmodule"),
]:
    subprocess.run(
        [
            *swift,
            *flags,
            "-module-name",
            "Foundation",
            mode,
            # Timeline contexts return Date, so the stand-in gains one.
            *(["-wmo", HERE / "URL.swift", timeline / "Date.swift"] if timeline else [HERE / "URL.swift"]),
            "-o",
            host / name,
        ],
        check=True,
        env=dict(os.environ, LD_LIBRARY_PATH=str(a.cache / "hostlibs")),
    )
extra = [
    image.HERE / n for n in ("Image.swift", "GlyphLine.swift", "TextPlane.swift")
] + [HERE / "Routing.swift"]


if keyboard:
    extra.extend([keyboard / "Keys.swift", keyboard / "Keyboard.swift"])


if editor:
    extra.extend([editor / "Editing.swift", editor / "TextEditor.swift"])


if scroll:
    extra.extend([scroll / "Offset.swift", scroll / "Scroll.swift"])


if access:
    extra.append(access / "Accessibility.swift")


if layer:
    extra.append(layer / "Layering.swift")


if items:
    extra.append(items / "Items.swift")


if field:
    extra.append(field / "Field.swift")


if controls:
    extra.append(controls / "Controls.swift")


if effects:
    extra.append(effects / "Compositing.swift")


if timeline:
    extra.append(timeline / "Timeline.swift")
if attributed:
    extra.append(attributed / "Attributed.swift")
if selection:
    extra.extend([selection / "Selection.swift", selection / "Session.swift"])
if transition:
    extra.append(transition / "Transition.swift")
if popover:
    extra.append(popover / "Popover.swift")
if task:
    extra.append(task / "Tasks.swift")
if mono:
    extra.append(mono / "Monospaced.swift")
if hover:
    extra.append(hover / "Hover.swift")
if values:
    extra.extend([values / "ValueAnimation.swift", values / "Variadic.swift", values / "RuntimeLog.swift"])
if safe:
    extra.append(safe / "SafeArea.swift")
if lifecycle:
    extra.extend([lifecycle / "Lifecycle.swift", lifecycle / "LifecycleSession.swift"])


originals = {}


def render(work, sources):
    """Swap the painter, hit test and semantic tree for patched copies."""
    target = work / "render"
    target.mkdir()
    for files in (sources, extra):
        for i, path in enumerate(files):
            name = Path(path).name
            if name in ("Image.swift", "Effects.swift", "Accessibility.swift"):
                original = originals.setdefault(name, Path(path))
                copy = target / name
                copy.write_bytes(original.read_bytes())
                files[i] = copy
    require("render copies", sorted(p.name for p in target.iterdir()),
            ["Accessibility.swift", "Effects.swift", "Image.swift"])
    subprocess.run(["patch", "-p1", "-F0", "-d", target, "-i", layer / "render.patch"], check=True)
    if effects:
        # Offscreen layers for the compositing effects, on top of layering's painter.
        subprocess.run(["patch", "-p1", "-F0", "-d", target, "-i", effects / "render.patch"], check=True)
    if transition:
        # Transition layers reuse the effects painter's offscreen pass.
        subprocess.run(["patch", "-p1", "-F0", "-d", target, "-i", transition / "render.patch"], check=True)


def inputs(work, sources):
    """Give the keyboard session a focus identity for text field editing.

    Every invocation patches fresh copies of the unpatched originals; extra is
    shared between builds, so a second call must not re-patch the first copy.
    """
    names = ("Environment.swift", "Keyboard.swift")
    target = work / "input"
    target.mkdir()
    for files in (sources, extra):
        for i, path in enumerate(files):
            name = Path(path).name
            if name in names:
                original = originals.setdefault(name, Path(path))
                copy = target / name
                copy.write_bytes(original.read_bytes())
                files[i] = copy
    require("input copies", sorted(p.name for p in target.iterdir()), list(names))
    before = {name: button.digest(originals[name]) for name in names}
    require("input originals unpatched", "struct EditingScope" in originals["Keyboard.swift"].read_text(), False)
    subprocess.run(["patch", "-p1", "-F0", "-d", target, "-i", field / "input.patch"], check=True)
    require("input originals unchanged", {name: button.digest(originals[name]) for name in names}, before)
    require("input patched forward", "struct EditingScope" in (target / "Keyboard.swift").read_text(), True)


def text(work, sources):
    """Give Text an AttributedString case, on a fresh copy of the original."""
    # Not work / "attributed": the attributed host client is linked there.
    target = work / "attributed-text"
    target.mkdir()
    for i, path in enumerate(sources):
        if Path(path).name == "Text.swift":
            original = originals.setdefault("Text.swift", Path(path))
            sources[i] = target / "Text.swift"
            sources[i].write_bytes(original.read_bytes())
    require("attributed copies", sorted(p.name for p in target.iterdir()), ["Text.swift"])
    require("text original unpatched", "case attributed(" in originals["Text.swift"].read_text(), False)
    subprocess.run(["patch", "-p1", "-F0", "-d", target, "-i", attributed / "text.patch"], check=True)
    require("text patched forward", "case attributed(" in (target / "Text.swift").read_text(), True)
    if mono:
        # Monospaced scopes resolve in Text and rasterize with the mono faces,
        # on a private TextPlane.swift next to the private Text.swift.
        private(work, sources, ["TextPlane.swift"], target)
        for patch in ("text.patch", "render.patch"):
            subprocess.run(["patch", "-p1", "-F0", "-d", target, "-i", mono / patch], check=True)
        require("mono patched forward", "MonospacedKey" in (target / "Text.swift").read_text(), True)


def private(work, sources, names, target):
    """Point sources and extra at fresh copies of the unpatched originals in target."""
    for files in (sources, extra):
        for i, path in enumerate(files):
            name = Path(path).name
            if name in names:
                original = originals.setdefault(name, Path(path))
                copy = target / name
                copy.write_bytes(original.read_bytes())
                files[i] = copy
    require("private copies", sorted(n for n in names if (target / n).exists()), sorted(names))


def lifecycle_sources(work, sources, target):
    """Lifecycle scopes follow structural identity (ui_lifecycle README)."""
    # Not work / "lifecycle": on Linux that path is the lifecycle client's output.
    scratch = work / "lifecycle-src"
    scratch.mkdir()
    private(work, sources, ["Structure.swift", "Items.swift"], scratch)
    for name in ("structure", "items"):
        subprocess.run(["patch", "-p1", "-F0", "-d", scratch, "-i", lifecycle / (name + ".patch")], check=True)
    if target:
        # The Linux routing build has no DrawingHost.swift.
        subprocess.run(["patch", "-p1", "-F0", "-d", work, "-i", lifecycle / "drawinghost.patch"], check=True)
    return scratch


def prepare(a, work, target):
    sources, pins = image.prepare(a, work, target)
    if scroll:
        layout = work / "Layout.swift"
        require(
            "scroll layout",
            button.digest(layout),
            "a24ea3a5deaee89e6198655066e43345b11b0cc7b01fc42d1c24b0b46fa76829",
        )
        subprocess.run(["patch", "-F0", layout, scroll / "layout.patch"], check=True)
    if access:
        require(
            "accessibility layout",
            button.digest(layout),
            "8672170e5c60982be16cfd43d99ff7003511ddce200cdb53cf28c685de728f6d",
        )
        subprocess.run(["patch", "-F0", layout, access / "layout.patch"], check=True)
    if layer:
        subprocess.run(["patch", "-F0", layout, layer / "layout.patch"], check=True)
        render(work, sources)
    if items:
        subprocess.run(["patch", "-F0", layout, items / "layout.patch"], check=True)
    if effects:
        subprocess.run(["patch", "-F0", layout, effects / "layout.patch"], check=True)
    if transition:
        subprocess.run(["patch", "-F0", layout, transition / "layout.patch"], check=True)
    for group in (hover, safe):
        if group:
            subprocess.run(["patch", "-F0", layout, group / "layout.patch"], check=True)
    if lifecycle:
        lifecycle_sources(work, sources, target)
    if field:
        inputs(work, sources)
    if attributed:
        text(work, sources)
    if selection:
        # Selected text leaves resolve their runs in the generated View.swift.
        view = work / "View.swift"
        require("view unpatched", "TextSelectionSession" in view.read_text(), False)
        subprocess.run(["patch", "-p1", "-F0", "-d", work, "-i", selection / "view.patch"], check=True)
        require("view patched forward", "TextSelectionSession.resolve" in view.read_text(), True)
    return sources, pins


def clients(raster, obj, lib):
    result = [("routing", ["-parse-as-library", HERE / "Host.swift"])]
    if keyboard:
        result.append(("keyboard", ["-parse-as-library", keyboard / "Host.swift"]))
    if editor:
        result.append(("editor", ["-parse-as-library", editor / "Host.swift"]))
    if scroll:
        result.append(("scroll", ["-parse-as-library", scroll / "Host.swift"]))
    if access:
        result.append(("accessibility", ["-parse-as-library", access / "Host.swift"]))
    if layer:
        result.append(("layering", ["-parse-as-library", layer / "Host.swift"]))
    if items:
        result.append(("items", ["-parse-as-library", items / "Host.swift"]))
    if field:
        result.append(("field", ["-parse-as-library", field / "Host.swift"]))
    if controls:
        result.append(("controls", ["-parse-as-library", controls / "Host.swift"]))
    if effects:
        result.append(("effects", ["-parse-as-library", effects / "Host.swift"]))
    if timeline:
        result.append(("timeline", ["-parse-as-library", timeline / "Host.swift"]))
    if attributed:
        result.append(("attributed", ["-parse-as-library", attributed / "Host.swift"]))
    if selection:
        result.append(("selection", ["-parse-as-library", selection / "Host.swift"]))
    if transition:
        result.append(("transition", ["-parse-as-library", transition / "Host.swift"]))
    if popover:
        result.append(("popover", ["-parse-as-library", popover / "Host.swift"]))
    # ui_mono's host compiles inside the SwiftUI module; its own check.py runs it.
    for name, group in (("task", task), ("hover", hover), ("values", values),
                        ("safe-area", safe), ("lifecycle", lifecycle)):
        if group:
            result.append((name, ["-parse-as-library", group / "Host.swift"]))
    return result


if popover:
    count = sum(GROUPS[f][1] for f in chosen)
    coverage, fixups = (654, 164 + count, 626 + count, 4), None
elif transition:
    coverage, fixups = (654, 159, 621, 4), None
elif selection:
    coverage, fixups = (654, 154, 616, 4), None
elif attributed:
    coverage, fixups = (654, 148, 610, 4), None
elif timeline:
    coverage, fixups = (654, 143, 605, 4), (411, {"rebase": 3578, "bind": 605})
elif effects:
    coverage, fixups = (654, 133, 595, 4), (380, {"rebase": 3464, "bind": 555})
elif controls:
    coverage, fixups = (654, 124, 586, 4), (380, {"rebase": 3338, "bind": 554})
elif field:
    coverage, fixups = (654, 112, 574, 4), (366, {"rebase": 3250, "bind": 539})
elif items:
    coverage, fixups = (654, 99, 561, 4), (366, {"rebase": 3131, "bind": 536})
elif layer:
    coverage, fixups = (654, 86, 548, 4), (362, {"rebase": 3034, "bind": 532})
elif access:
    coverage, fixups = (654, 67, 529, 4), (362, {"rebase": 2889, "bind": 530})
elif scroll:
    coverage, fixups = (654, 43, 505, 4), (359, {"rebase": 2832, "bind": 527})
elif editor:
    coverage, fixups = (654, 35, 497, 4), (356, {"rebase": 2690, "bind": 506})
elif keyboard:
    coverage, fixups = (654, 31, 493, 4), (349, {"rebase": 2643, "bind": 492})
else:
    coverage, fixups = (654, 17, 479, 4), (340, {"rebase": 2543, "bind": 462})

if shared:
    # The shared-Foundation profile links no stand-in, so its fixups differ
    # from the pins above. They come from its own ARM64 replay (SDK, scratch
    # 0228e344 of this checker for the timeline).
    fixups = ((524, {"rebase": 4379, "bind": 806}) if len(chosen) == len(GROUPS)  # SDK, #899 2050b705
              else None if chosen
              else (452, {"rebase": 3844, "bind": 673}) if popover  # SDK, #889 86c1e93d with ColorKit
              else (448, {"rebase": 3677, "bind": 647}) if transition  # SDK, #889 676f6412
              else (448, {"rebase": 3633, "bind": 638}) if selection  # SDK, #889 86c1e93d
              else (445, {"rebase": 3567, "bind": 627}) if attributed  # SDK, scratch 57bc4d52
              else (419, {"rebase": 3554, "bind": 599}) if timeline else None)
    print("shared Foundation", button.digest(shared / "Foundation"), flush=True)

UT = "/usr/lib/swift/libswiftUniformTypeIdentifiers.dylib"
framework, group, *_ = button.check_group(
    a,
    HERE,
    extra,
    "c24fb0c05961481f17bdfe663675f48516be744ada4c98420f292e26b3480d61",
    coverage,
    fixups,
    prepare,
    scroll=scroll,
    access=access,
    layer=layer,
    items=items,
    field=field,
    controls=controls,
    effects=effects,
    timeline=timeline,
    attributed=attributed,
    selection=selection,
    transition=transition,
    popover=popover,
    groups=[
        button.Group(name, path / "imports.txt", demand, support, drop)
        for name, path, demand, support, drop in [
            ("task", task, ["TaskDemand.swift"], set(), set()),
            ("mono", mono, ["MonoDemand.swift"], set(), set()),
            # The optimized existential conversion takes the witness table,
            # so the client demands WP where Ghostty binds Mc (ui_hover).
            ("hover", hover, ["HoverDemand.swift"], {"_$s7SwiftUI20_HoverRegionModifierVAA04ViewE0AAWP"},
             {"_$s7SwiftUI20_HoverRegionModifierVAA04ViewE0AAMc"}),
            ("values", values, ["ValueDemand.swift", "LogDemand.swift"],
             {"_$s7SwiftUI13_VariadicViewO4TreeVMa", "_$s7SwiftUI18_AnimationModifierVMa"}, set()),
            ("safe area", safe, ["SafeAreaDemand.swift"], {"_$s7SwiftUI30_EnvironmentKeyWritingModifierVMa"}, set()),
            ("lifecycle", lifecycle, ["LifecycleDemand.swift"],
             button.layout.read(lifecycle / "support.txt") if lifecycle else set(), set()),
        ]
        if path
        for demand in [[path / f for f in demand]]
    ],
    flags_extra=flags,
    keyboard=keyboard,
    editor=editor,
    linked_objects=[host / "raster.o", host / "Present.o", *([] if shared else [host / "URL.o"])],
    foundation=shared / "Foundation" if shared else None,
    libraries=[
        (image.FT, "50eb8c5878b0497f71e3b9a7e4210da292a57abc9904cecedbd4cd63098b0c1f"),
        (image.CG, "48ddc4b443623091e2ddd6abe971d70d11b0d831f688ba1542f9b4948e94c033"),
    ],
    external=[
        (
            UT,
            uti / Path(UT).name,
            "c1cd8009f30e3345aeec71ad7c6c303587c1b945dd17911e4b0237cff94d3e89",
        )
    ],
)
# Link the independent consumer against only the restricted exports.
core = a.runtime / "install/lib/swift/libswiftCore.dylib"
providers = [
    framework,
    core,
    a.numeric / "libswiftCoreGraphics.dylib",
    # The separate layering client's value witnesses call bzero.
    a.sdk / "usr/lib/libSystem.B.dylib",
    # Only the shared Foundation provides URL and Date to the strict client.
    *([shared / "Foundation"] if shared else []),
    # The lifecycle client's publisher constraint takes Combine.Publisher.
    *([a.combine] if lifecycle else []),
    # UT stays last: the negative control below drops it.
    uti / Path(UT).name,
]
client = a.work / "StrictClient"
cmd = [*ld, "-dylib", a.work / "Client.o", *providers]
subprocess.run([*cmd, "-o", client], check=True)
bindings = button.probe.chained(client.read_bytes())
require("client ordinals", all(o > 0 and not w for n, o, w in bindings), True)
FD = button.prior.FD
swiftui = button.probe.macho.read(framework.read_bytes())["id"]
dylibs = button.probe.macho.read(client.read_bytes())["dylibs"]
# Every group name binds by library: SwiftUI's to SwiftUI, and with the
# shared Foundation, Foundation's (URL and Date metadata) to Foundation.
require("strict client", {n: dylibs[o - 1]["name"] for n, o, w in bindings if n in group},
        {n: FD if shared and shims.foundation_owned(n) else swiftui for n in group})
# Ghostty binds URL and Date metadata from Foundation (ordinal 4, checked in
# check_group). With the shared Foundation the strict client binds them to it;
# otherwise it has no Foundation and the SwiftUI stand-in exports them.
owner = FD if shared else swiftui
if controls:
    url = [(dylibs[o - 1]["name"], w) for n, o, w in bindings if n == "_$s10Foundation3URLVMa"]
    require("strict URL metadata provider", url, [(owner, False)])
if timeline:
    date = sorted((n, dylibs[o - 1]["name"], w) for n, o, w in bindings if n.startswith("_$s10Foundation4DateV"))
    require("strict Date binds", date,
            [("_$s10Foundation4DateVMa", owner, False), ("_$s10Foundation4DateVMn", owner, False)])
    # Negative control: the same link without the Date provider must fail.
    missing = ([p for p in providers if p != shared / "Foundation"] if shared
               else [framework.parent / "NoDate", *providers[1:]])
    nodate = subprocess.run([*ld, "-dylib", a.work / "Client.o", *missing,
                             "-o", a.work / "nodate"], capture_output=True, text=True, check=False)
    require("strict client without Date provider",
            nodate.returncode != 0 and "_$s10Foundation4DateVMn" in nodate.stderr
            and "_$s10Foundation4DateVMa" in nodate.stderr, True)
if shared:
    # No Foundation definition may be linked into SwiftUI itself.
    require("SwiftUI Foundation definitions",
            sorted(n for n in button.prior.exports(framework) if shims.foundation_owned(n)), [])
    require("SwiftUI Foundation binds", all(
        o == 6 for n, o, _ in button.probe.chained(framework.read_bytes()) if shims.foundation_owned(n)), True)
failure = subprocess.run(
    [*cmd[:-1], "-o", a.work / "missing"], capture_output=True, text=True, check=False
)
require(
    "missing UTType",
    failure.returncode != 0
    and "_$s22UniformTypeIdentifiers6UTTypeVMn" in failure.stderr,
    True,
)
info = button.probe.macho.read(framework.read_bytes())
methods = button.output("llvm-nm", a.sdk / button.prior.FD[1:])
for selector, method in [
    (
        "hasItemConformingToTypeIdentifier:",
        "-[NSItemProvider hasItemConformingToTypeIdentifier:]",
    ),
    ("URLWithString:", "+[NSURL(NSURL) URLWithString:]"),
]:
    # The stand-in URL sends URLWithString: from SwiftUI; a shared Foundation
    # owns URL parsing, so SwiftUI must not.
    require(selector, selector in info["selectors"], not (shared and selector == "URLWithString:"))
    require(method, any(method in line for line in methods), True)
require(
    "native routing imports",
    {
        (n, o)
        for n, o, _ in button.probe.chained(framework.read_bytes())
        if o == 13 or n == "_OBJC_CLASS_$_NSURL"
    },
    {
        *([] if shared else [("_OBJC_CLASS_$_NSURL", 6)]),
        ("_$s22UniformTypeIdentifiers6UTTypeVMn", 13),
        ("_$s22UniformTypeIdentifiers6UTTypeVMa", 13),
        ("_$s22UniformTypeIdentifiers6UTTypeV10identifierSSvg", 13),
    },
)
references = {
    int(row[2], 16): row[-1]
    for row in button.prior.rows(a.thin)
    if row[4] == "bind" and row[-1] in group
}
names = [references[0x100F3A650 + 8 * i] for i in range(6)]
symbols = {
    line.split()[-1]: int(line.split()[0], 16)
    for line in button.output("llvm-nm", "-ngU", framework)
    if line.split() and line.split()[-1] in names
}
require(
    "DropDelegate descriptor order",
    [symbols[n] - symbols[names[0]] for n in names],
    [0, 24, 32, 40, 48, 56],
)
linux_module, linux_library = [], []
if values:
    # Linux stands in for libsystem_trace with the repository's os_log runtime.
    for unit in ("runtime", "decode"):
        obj = host / f"oslog-{unit}.o"
        subprocess.run(["clang", "-ffreestanding", "-fPIC", "-c",
                        HERE.parents[3] / "runtime/oslog" / f"{unit}.c", "-o", obj], check=True)
        linux_library.append(obj)
    linux_module.extend(["-Xcc", f"-fmodule-map-file={values / 'RuntimeLog.modulemap'}"])
if lifecycle:
    # OpenCombine from the ui_observation output, for the library and every client.
    obs = a.observation / "linux"
    linux_module.extend(["-I", obs, "-I", a.observation / "COpenCombineHelpers/include", "-L", obs,
                         "-lCombine", "-Xlinker", "-rpath", "-Xlinker", obs])
image.stroke.native(a, extra, prepare, clients, link_raster=True,
                    module_flags=linux_module, library_flags=linux_library)
if fixups is None:
    sys.exit("UNPINNED: every other check passed; pin the printed fixup counts")
print(f"PASS {coverage[2]} strong total, {coverage[0] - coverage[2]} remaining")
