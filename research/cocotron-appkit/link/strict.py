"""Strictly link the text dependencies of the AppKit export experiment."""
import argparse
from collections import Counter
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.check import UI, KEYS, digest, measure, output, probe

CT = "/System/Library/Frameworks/CoreText.framework/Versions/A/CoreText"
CF = "/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation"
FD = "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation"
OBJC = "/usr/lib/libobjc.A.dylib"
SYSTEM = "/usr/lib/libSystem.B.dylib"
TRACKING = "_kCTTrackingAttributeName"
STRING = "___CFConstantStringClassReference"
UNITS = ("NSTextAttributeKeys", "NSParagraphStyle", "NSMutableParagraphStyle", "NSTextTab",
         "NSTextList", "NSTextBlock", "NSTextTable", "NSTextTableBlock", "UIFoundationGraphicsContext")


def compile_objects(src, work):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        probe.require_equal(name, output("git", "-C", src/name, "rev-parse", "HEAD"), [pin["rev"]])
    work.mkdir()
    profile = measure.load("profile.json")
    headers = [f"-ffile-prefix-map={src}=/tirol-src"] + measure.header_map(str(src), str(work), profile)

    def compile_one(path):
        obj = work/(path.stem + ".o")
        cmd = measure.command(str(src), str(work), profile, None, "clang", str(path), str(obj), headers)
        subprocess.run(cmd, check=True)
        return obj

    ui = [compile_one(src/"darling/src/private-frameworks/UIFoundation/src"/(n + ".m"))
          for n in UNITS]
    # The C unit includes its own headers and cannot use the Objective-C prefix.
    profile["appkit"]["prefix"] = []
    return compile_one(src/"darling-cocotron/CoreText/constants.c"), ui


def check_bindings(image, imports, counts):
    libraries = [d["name"] for d in image["dylibs"]]
    probe.require_equal("dependencies", [(d["name"], d["kind"]) for d in image["dylibs"]],
                        [(name, "load") for name in counts])
    if any(not 1 <= ordinal <= len(libraries) or weak for _, ordinal, weak in imports):
        raise ValueError("unexpected special ordinal or weak import")
    actual = Counter(libraries[o - 1] for _, o, _ in imports)
    probe.require_equal("bindings", dict(actual), counts)


def verify(path, install, counts, required):
    data = path.read_bytes()
    image = probe.macho.read(data)
    probe.require_equal("image", (image["id"], image["filetype"], image["subtype"]),
                        (install, "dylib", "arm64"))
    imports = probe.chained(data)
    check_bindings(image, imports, counts)
    exports = {line.split()[1] for line in output("llvm-objdump", "--macho", "--exports-trie", path)
               if line.startswith("0x")}
    probe.require_equal("missing exports", required - exports, set())
    print(path.name, digest(path), len(exports), "direct exports,", len(imports), "imports")
    return imports


def build(src, work, sdk):
    constants, units = compile_objects(src, work)
    common = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "11", "11",
              "-dylib", "-fixup_chains", "-no_uuid", "-adhoc_codesign", "-Z", "-syslibroot", sdk]
    ct, ui = work/"CoreText", work/"UIFoundation"
    foundation, cf, objc, system = [sdk/n.lstrip("/") for n in (FD, CF, OBJC, SYSTEM)]
    subprocess.run(common + ["-install_name", CT, "-compatibility_version", "1",
                             "-current_version", "1", constants, cf, "-o", ct], check=True)
    probe.require_equal("constant string", verify(ct, CT, {CF: 1}, {TRACKING}), [(STRING, 1, False)])
    subprocess.run(common + ["-install_name", UI, "-compatibility_version", "1",
                             "-current_version", "547.5", *units, ct, foundation, cf, objc, system,
                             "-o", ui], check=True)
    imports = verify(ui, UI, {CT: 1, FD: 7, CF: 18, OBJC: 14, SYSTEM: 6}, KEYS)
    probe.require_equal("tracking", [r for r in imports if r[1] == 1], [(TRACKING, 1, False)])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("src", "work", "sdk"):
        parser.add_argument(name, type=lambda x: Path(x).resolve())
    args = parser.parse_args()
    build(args.src, args.work, args.sdk)
