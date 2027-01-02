# SPDX-License-Identifier: Apache-2.0
"""Strict ARM64 Image and separate client replay."""

import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.ui_image.presentation import bridge
from link.ui_stroke import check as stroke

button = stroke.button
require = button.require


def prepare(a, work, target):
    src, pins = stroke.prepare(a, work, target)
    if target:
        source = a.host / "Host.swift"
        updated = work / "DrawingHost.swift"
        code = source.read_text()
        marker = "    open var rootView: Content {"
        require("root setter", code.count(marker), 1)
        updated.write_text(
            code.replace(
                "public import HostingKit",
                "public import HostingKit\nimport ObjectiveC\nimport Presentation",
            ).replace(marker, (PRESENT / "draw.swift.inc").read_text() + "\n" + marker)
        )
        src[src.index(source)] = updated
    layout = work / "Layout.swift"
    require(
        "layout",
        button.digest(layout),
        "da9c398323cb95000f2570ded635deceb83c91379a0bc6a6d27069bba0539bd7",
    )
    code = (
        layout.read_text()
        .replace(
            "    case shape(ShapePaint)",
            "    case shape(ShapePaint)\n    case bitmap(BitmapLeaf)",
        )
        .replace(
            "            if case .shape = rule",
            """            if case .bitmap(let image) = rule {
                let w = Double(image.plane.width), h = Double(image.plane.height)
                return image.resize == nil ? leaf(w, h) : leaf(width ?? w, height ?? h)
            }
            if case .shape = rule""",
        )
        .replace(
            "case .stack, .reader, .shape:", "case .stack, .reader, .shape, .bitmap:"
        )
    )
    layout.write_text(code)
    view = work / "View.swift"
    view.write_text(
        view.read_text().replace(
            "invalidText, unavailableRGB", "invalidText, unavailableRGB, missingImage"
        )
    )
    return [*src, stroke.HERE / "Paths.swift", stroke.HERE / "Effects.swift"], pins


def compile_raster(headers, host, raster):
    subprocess.run(
        [
            "clang",
            "-target",
            "arm64-apple-macos27",
            "-O2",
            "-isysroot",
            headers,
            "-I",
            os.environ["FREETYPE_INCLUDE"],
            "-fblocks",
            "-DDARLING",
            "-c",
            raster / "raster.c",
            "-o",
            host / "raster.o",
        ],
        check=True,
    )


CG = "/System/Library/Frameworks/CoreGraphics.framework/Versions/A/CoreGraphics"
FT = "/usr/lib/libfreetype.6.dylib"
PRESENT = HERE / "presentation"


def compile_present(headers, host, name="Present"):
    subprocess.run(
        [
            "clang",
            "-target",
            "arm64-apple-macos27",
            "-O2",
            "-isysroot",
            headers,
            "-F"
            + str(
                headers / "System/Library/Frameworks/CoreServices.framework/Frameworks"
            ),
            "-fblocks",
            "-DDARLING",
            "-c",
            PRESENT / (name + ".m"),
            "-o",
            host / (name + ".o"),
        ],
        check=True,
    )


def build(a):
    host = a.work.parent / (a.work.name + "-headers")
    host.mkdir()
    for name, pin in [
        (
            "ColorKit.h",
            "da8aaf07ee66af33d6c2f91e4280254e7db8f18d15c3e4fb30db7c7eb6625358",
        ),
        (
            "module.modulemap",
            "55700f29fb8e02a2f6758a22e278076a178c9f972a8afe9d3a38313120f118f8",
        ),
    ]:
        require(name, button.digest(a.color / name), pin)
        (host / name).write_bytes((a.color / name).read_bytes())
    (host / "Bridge.h").write_bytes((HERE / "Bridge.h").read_bytes())
    with (host / "ColorKit.h").open("a") as f:
        f.write('\n#import "Bridge.h"\n')
    a.color = host
    extra = [HERE / "Image.swift", HERE / "GlyphLine.swift", HERE / "TextPlane.swift"]
    raster = stroke.raster_source()
    headers = button.prior.toolchain(a)[0]
    compile_raster(headers, host, raster)
    compile_present(headers, host)
    bridge.build(a.cache, a.runtime, headers, host)
    image, *_ = button.check_group(
        a,
        HERE,
        extra,
        "0fdaefb9dc4f1846970865a939d54d51d68b3019146757dc111811ec05a01c4d",
        (654, 14, 462, 4),
        (330, {"rebase": 2440, "bind": 443}),
        prepare,
        flags_extra=[
            "-I",
            host,
            "-Xcc",
            f"-fmodule-map-file={PRESENT}/module.modulemap",
            "-Xcc",
            f"-fmodule-map-file={raster}/module.modulemap",
        ],
        linked_objects=[host / "raster.o", host / "Present.o"],
        libraries=[
            (
                FT,
                "50eb8c5878b0497f71e3b9a7e4210da292a57abc9904cecedbd4cd63098b0c1f",
            ),
            (CG, "48ddc4b443623091e2ddd6abe971d70d11b0d831f688ba1542f9b4948e94c033"),
        ],
    )
    providers(a, image)
    native(a, extra)
    print("PASS 14 new strong, 462 strong and 4 weak total, 192 strong remaining")


def providers(a, image):
    setter = "_$s7SwiftUI13NSHostingViewC04rootD0xvsTj"
    require(
        "root setter demand",
        setter in button.output("llvm-nm", "-uj", a.work / "Client.o")
        and setter in button.prior.exports(image),
        True,
    )
    require(
        "flipped override",
        "_$s7SwiftUI13NSHostingViewC9isFlippedSbvgTo"
        in button.output("llvm-nm", "-j", image),
        True,
    )
    full = a.work / "Full.o"
    require(
        "drawRect thunk",
        "_$s7SwiftUI13NSHostingViewC4drawyySo6CGRectVFTo"
        in button.output("llvm-nm", "-j", full),
        True,
    )
    require(
        "presentation demand",
        "_TirolPresent" in button.output("llvm-nm", "-uj", full),
        True,
    )
    data = image.read_bytes()
    required = {
        "_CGContextDrawImage": 12,
        "_CGImageCreate": 12,
        "_CGContextScaleCTM": 12,
        "_CGContextTranslateCTM": 12,
        "_OBJC_CLASS_$_NSImage": 5,
        "_OBJC_CLASS_$_NSBitmapImageRep": 5,
        "_NSDeviceRGBColorSpace": 5,
        "_OBJC_CLASS_$_NSBundle": 6,
    }
    required.update(
        {
            "_FT_" + n: 11
            for n in [
                "Done_Face",
                "Done_FreeType",
                "Get_Char_Index",
                "Get_Kerning",
                "Init_FreeType",
                "Load_Glyph",
                "New_Face",
                "Select_Charmap",
                "Set_Pixel_Sizes",
            ]
        }
    )
    require(
        "image providers",
        {n: o for n, o, _ in button.probe.chained(data) if n in required},
        required,
    )
    loads = [d["name"] for d in button.probe.macho.read(data)["dylibs"]]
    _, _, ld = button.prior.toolchain(a)
    paths = [a.sdk / n[1:] for n in loads]
    for i in (0, 7):
        paths[i] = a.runtime / "install/lib/swift" / paths[i].name
    paths[3] = a.numeric / paths[3].name
    paths[9] = a.combine
    for ordinal, name in [(5, "AppKit"), (11, "FreeType"), (12, "CoreGraphics")]:
        omit(a, ld, paths, ordinal, name, required)


def omit(a, ld, paths, ordinal, name, required):
    paths = paths.copy()
    paths.pop(ordinal - 1)
    result = subprocess.run(
        [
            *ld,
            "-dylib",
            a.base / "Shortcuts.o",
            a.base / "Constants.o",
            a.work / "Full.o",
            a.color / "raster.o",
            a.color / "Present.o",
            *paths,
            "-o",
            a.work / "omitted",
        ],
        check=False,
        capture_output=True,
        text=True,
    )
    (a.work / f"omit-{name}.log").write_text(result.stderr)
    require(
        f"missing {name}",
        result.returncode != 0
        and all(
            "undefined symbol: " + n in result.stderr
            for n, o in required.items()
            if o == ordinal
        ),
        True,
    )


def native(a, extra):
    capture = Path(os.environ["IMAGE_CAPTURE"])
    require(
        "signed symbol",
        button.digest(capture),
        "81dc267ae9f46c2a4d8535ab233ad33beab6bb51e27f7adfbb49072a9aad9cf9",
    )
    require(
        "font",
        button.digest(Path("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf")),
        "ae7b7855e115a5966d8b1b3f80f254ccc117ec86f9965e202ee2940453837280",
    )
    (a.work / "plus.rgba").write_bytes(capture.read_bytes())
    label = capture.with_name("label.rgba")
    require(
        "signed label",
        button.digest(label),
        "283347f48bf744d9e3c02ec8d85acc6b47eac59f1776c784d956b621b7b59352",
    )
    require(
        "bold",
        button.digest(Path("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf")),
        "5c1247acef7f2b8522a31742c76d6adcb5569bacc0be7ceaa4dc39dd252ce895",
    )
    (a.work / "label.rgba").write_bytes(label.read_bytes())
    client = a.work / "Host.swift"
    client.write_bytes((HERE / "Host.swift").read_bytes())

    def additional(raster, obj, lib):
        return [("images", ["-parse-as-library", client])]

    stroke.native(a, extra, prepare, additional, link_raster=True)


if __name__ == "__main__":
    build(button.arguments(__doc__))
