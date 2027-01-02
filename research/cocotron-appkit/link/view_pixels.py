"""Compile the ARM64 NSView probe or compare a separate QMP framebuffer dump."""
import argparse
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.first_window import AK, CLASSES, compile_probe, exports, output, require
from link.onyx import CG


def build(src, appkit, graphics, work):
    obj = work/"view.o"
    selectors = compile_probe(src, work, Path(__file__).with_suffix(".m"), obj)
    require("view selectors", selectors, {
        "currentContext", "CGContext", "drawRect:", "sharedApplication",
        "initWithContentRect:styleMask:backing:defer:", "initWithFrame:", "setContentView:",
        "orderFront:", "isVisible", "display", "flushWindow", "orderOut:"})
    ui = CLASSES | {"_OBJC_CLASS_$_NSView", "_OBJC_METACLASS_$_NSView",
                    "_OBJC_CLASS_$_NSGraphicsContext"}
    drawing = {"_CGContextFillRect", "_CGContextSetRGBFillColor"}
    runtime = {"_OBJC_METACLASS_$_NSObject", "__objc_empty_cache", "_objc_alloc",
               "_objc_autoreleasePoolPop", "_objc_autoreleasePoolPush", "_objc_msgSend",
               "_objc_release", "_write"}
    require("view imports", set(output("llvm-nm", "-u", obj)), ui | drawing | runtime)
    for path, name, needed in [(appkit, AK, ui), (graphics, CG, drawing)]:
        require("provider", output("llvm-objdump", "--macho", "--dylib-id", path)[-1], name)
        require("missing provider exports", needed - exports(path), set())
    print("ARM64 object only: 5 AppKit, 2 CoreGraphics and 8 runtime imports")


def expected():
    # X01 places the first surface at (32,24) on a 2x output. PPM is top-down.
    bg = bytes.fromhex("1d2b36")
    fb = bytearray(bg * (800 * 600))
    for y in range(400):
        row = b"\x00\x00\xff" * 640
        if y < 126:
            row = b"\xff\x00\x00" * 194 + row[194*3:]
        if y >= 318:
            row = row[:418*3] + b"\x00\xff\x00" * 222
        start = ((48 + y) * 800 + 64) * 3
        fb[start:start+len(row)] = row
    return b"P6\n800 600\n255\n" + fb


def check(data):
    want = expected()
    require("PPM length", len(data), len(want))
    if data != want:
        offset = next(i for i, (a, b) in enumerate(zip(data, want)) if a != b)
        raise ValueError(f"screen differs at byte {offset}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)
    compile_args = modes.add_parser("build")
    for name in ("src", "appkit", "graphics", "work"):
        compile_args.add_argument(name, type=lambda p: Path(p).resolve())
    modes.add_parser("check").add_argument("ppm", type=Path)
    args = parser.parse_args()
    if args.mode == "build":
        build(args.src, args.appkit, args.graphics, args.work)
    else:
        check(args.ppm.read_bytes())
        print("480000 pixels match. Verify the guest executable and draw trace separately.")
