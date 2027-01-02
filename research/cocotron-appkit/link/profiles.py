"""Measure the named ICC profile dependency of Onyx2D on the host."""
import argparse
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.onyx import CG, GRAPHICS, O2, ONYX, digest, inspect, link, measure, output, require
from link.strict import CF, SYSTEM, verify

COLOR = "/System/Library/Frameworks/ColorSync.framework/Versions/A/ColorSync"
NAMES = {"_ColorSyncProfileCreateWithName", "_ColorSyncProfileCopyData",
         "_kColorSyncGenericRGBProfile", "_kColorSyncGenericGrayProfile"}
TYPE_ID = "_ColorSyncProfileGetTypeID"
WEAK = "___darling_vchroot_expand"


def constants(source):
    # Only string data. Do not compile the unrelated function implementations
    # or the STUB_VERBOSE constructor in the same upstream file.
    lines = re.findall(r'^CFStringRef \w+ += CFSTR\("[^"\n]*"\);$', source, re.M)
    return "#include <ColorSync/ColorSync.h>\n" + "".join(line + "\n" for line in lines)


def objects(d, w):
    root = d/"src/frameworks/ColorSync"
    c = w/"constants.c"
    c.write_text(constants((root/"src/ColorSync.c").read_text()))
    require("constant declarations", digest(c),
            "9ec30cd0337590bc97494ec82cde0927c8993dcf20553acb033b4774785b0f8c")
    headers = d/"Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk/usr/include"
    cc = ["clang", "-target", "arm64-apple-macos11", "-nostdinc", "-isystem",
          output("clang", "-print-resource-dir")[0] + "/include", "-isystem", headers,
          "-isystem", d/"src/include", "-isystem", d/"framework-include",
          "-isystem", d/"framework-private-include", "-I", root/"include", "-fblocks", "-O2"]
    files = [root/"src"/(name + ".c") for name in ("ColorSyncProfile", "ICCBuilder", "ICCProfile")]
    result = []
    for source in [*files, c]:
        obj = w/(source.stem + ".o")
        subprocess.run([*cc, "-c", source, "-o", obj], check=True)
        result.append(obj)
    return result


def check_onyx(info, binds, demand):
    require("profile requests", {n for n in demand if "ColorSync" in n}, NAMES)
    require("libraries", [(d["name"], d["kind"]) for d in info["dylibs"]], [(COLOR, "load")])
    expected = [(n, 1 if n in NAMES else -2, n == WEAK) for n in demand]
    require("Onyx2D bindings", sorted(binds), sorted(expected))


def check_graphics(info, before, after):
    require("graphics libraries", [(d["name"], d["kind"]) for d in info["dylibs"]],
            [(COLOR, "load")])
    require("type ID originally unresolved", [b for b in before if b[0] == TYPE_ID],
            [(TYPE_ID, -2, False)])
    require("profile data already resolved", [b for b in before if b[0] == "_ColorSyncProfileCopyData"],
            [("_ColorSyncProfileCopyData", 1, False)])
    expected = [(n, 1 if n == TYPE_ID else o, weak) for n, o, weak in before]
    require("graphics binding delta", sorted(after), sorted(expected))


def run(a):
    require("Darling", output("git", "-C", a.darling, "rev-parse", "HEAD"),
            [measure.load("pins.json")["darling"]["rev"]])
    flat = a.onyx/"Onyx2D.flat"
    require("Onyx2D requests", digest(flat), ONYX)
    oo = sorted(a.onyx.glob("*.o"))
    require("Onyx2D objects", len(oo), 101)
    w = a.work
    w.mkdir()
    if a.graphics:
        require("graphics requests", digest(a.graphics/"CoreGraphics.flat"), GRAPHICS)
        cg = sorted(a.graphics.rglob("*.o"))
        require("graphics objects", len(cg), 79)
    names = NAMES | {TYPE_ID} if a.graphics else NAMES
    allow = w/"profiles.txt"
    cmd = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "11", "11",
           "-dylib", "-install_name", COLOR, "-compatibility_version", "1",
           "-current_version", "4.7", "-dead_strip", "-exported_symbols_list", allow,
           "-fixup_chains", "-adhoc_codesign", "-no_uuid", *objects(a.darling, w)]
    if a.graphics:
        old = w/"original"
        old.mkdir()
        allow.write_text("".join(n + "\n" for n in sorted(NAMES)))
        subprocess.run([*cmd, "-undefined", "dynamic_lookup", "-o", old/"ColorSync"], check=True)
        _, original, _ = inspect(old/"ColorSync", COLOR)
        require("original exports", original, NAMES)
        _, _, before = link(old, CG, cg, [old/"ColorSync"], ("64", "1070.22"))
    allow.write_text("".join(n + "\n" for n in sorted(names)))
    image = w/"ColorSync"
    subprocess.run([*cmd, "-undefined", "dynamic_lookup", "-o", image], check=True)
    info, exports, imports = inspect(image, COLOR)
    require("profile exports", exports, names)
    require("profile dependencies", info["dylibs"], [])
    require("profile imports", digest(w/"ColorSync.flat"),
            "9fc2a60129452362b25eb30e5863246295fca2505060677be34b159bfa4f2499")
    require("profile strengths", [(o, weak) for _, o, weak in imports], [(-2, False)] * 20)
    if a.sdk:
        image = w/"ColorSync.strict"
        providers = [a.sdk/name.lstrip("/") for name in (CF, SYSTEM)]
        subprocess.run([*cmd, "-Z", "-syslibroot", a.sdk, *providers, "-o", image], check=True)
        bound = verify(image, COLOR, {CF: 15, SYSTEM: 5}, names)
        require("strict requests", sorted(n for n, _, _ in bound), sorted(n for n, _, _ in imports))
    if a.graphics:
        info, _, after = link(w, CG, cg, [image], ("64", "1070.22"))
        check_graphics(info, before, after)
    info, _, binds = link(w, O2, oo, [image], ("1", "1"))
    check_onyx(info, binds, set(flat.read_text().splitlines()))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("darling", "onyx", "work"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--graphics", type=Path)
    parser.add_argument("--sdk", type=Path)
    run(parser.parse_args())
