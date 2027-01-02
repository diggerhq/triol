"""Compile a window lifecycle probe and check selector coverage before guest linking."""
import argparse
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import AK, exports, measure, output, require

CLASSES = {"_OBJC_CLASS_$_NSApplication", "_OBJC_CLASS_$_NSWindow"}
RUNTIME = {"_objc_alloc", "_objc_msgSend", "_objc_release", "_objc_autoreleasePoolPush",
           "_objc_autoreleasePoolPop", "___CFConstantStringClassReference", "_write", "_strcmp"}
WINDOW = {"initWithContentRect:styleMask:backing:defer:", "isVisible", "windowNumber",
          "setTitle:", "makeKeyAndOrderFront:", "display", "flushWindow", "orderOut:"}


def compile_probe(src, work, source, obj):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", src/name, "rev-parse", "HEAD"), [pin["rev"]])
    work.mkdir()
    profile = measure.load("profile.json")
    flags = measure.header_map(str(src), str(work), profile)
    subprocess.run(measure.command(str(src), str(work), profile, None, "clang",
                                   str(source), str(obj), flags), check=True)
    require("object architecture", output("llvm-lipo", "-archs", obj)[0].strip(), "arm64")
    names = output("llvm-objdump", "--macho", "--section=__TEXT,__objc_methname", obj)
    selectors = {line.split()[1] for line in names if re.match(r"^[0-9a-f]{16}\s", line)}
    return selectors


def run(src, appkit, work):
    obj = work/"window.o"
    selectors = compile_probe(src, work, Path(__file__).with_suffix(".m"), obj)
    require("external calls", set(output("llvm-nm", "-u", obj)), CLASSES | RUNTIME)
    require("selector coverage", selectors, WINDOW | {"sharedApplication", "activateIgnoringOtherApps:", "run"})
    require("AppKit install name", output("llvm-objdump", "--macho", "--dylib-id", appkit)[-1], AK)
    require("missing exports", CLASSES - exports(appkit), set())
    methods = {line.split(" t ", 1)[1] for line in output("llvm-nm", appkit) if " t " in line}
    needed = {f"-[NSWindow {name}]" for name in WINDOW} | {"+[NSApplication sharedApplication]"}
    needed.update({"-[NSApplication activateIgnoringOtherApps:]", "-[NSApplication run]"})
    require("missing method symbols", needed - methods, set())
    print("ARM64 object only: 2 AppKit classes, 11 method symbols, 8 runtime imports")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "appkit", "work"):
        parser.add_argument(arg, type=lambda path: Path(path).resolve())
    run(**vars(parser.parse_args()))
