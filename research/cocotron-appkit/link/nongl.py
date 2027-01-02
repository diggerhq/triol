"""Measure an AppKit configuration with no OpenGL backend on the host."""
import argparse
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link import check
from link.appkit import exports
from link.check import AK, HERE, digest, measure, object_name, probe
from link.onyx import diagnostic, require

# One-based, inclusive ranges in the exact pinned sources only.
EDITS = {
    # GL flush pacing only. Keep update notifications, visible windows and rethrow.
    "NSApplication": ("5c5f8bc5899314751bf79c3dee220a345ca3af8063369162ea8fb60479434ff2",
                      [(2959, 2959), (2967, 2967), (2970, 2970)]),
    # Opaque GL view shortcut, fullscreen GL updates and GL-only subwindows.
    "NSWindow": ("337f89b03ce93ac0c28678794d1270eb857e6efb508b92a540acafa72763376e",
                 [(4075, 4078), (5720, 5722), (5735, 5735), (5750, 5750),
                  (6602, 6602), (6605, 6605), (7031, 7037), (7048, 7048)]),
}


def source_text(orig):
    name = orig.stem
    sha, ranges = EDITS[name]
    require(name, digest(orig), sha)
    lines = orig.read_text().splitlines(keepends=True)
    for first, last in ranges:
        lines[first-1:last] = ["\n"] * (last-first+1)
    if name == "NSWindow":
        # Keep collection and ordering of ordinary layer-backed subwindows.
        for line, arg in [(7024, "NSArray *glContexts"), (7039, "glContexts"),
                          (7049, "glContexts"), (7061, "[NSOpenGLContext _contextsAttachedToWindow: self]")]:
            require("GL argument", lines[line-1].count(arg + ", "), 1)
            lines[line-1] = lines[line-1].replace(arg + ", ", "")
    return "".join(lines)


def rebuild(a, name, headers, profile):
    orig = a.src/"darling-cocotron/AppKit"/(name + ".m")
    temp = a.work/orig.name
    temp.write_text(source_text(orig))
    app = name == "NSApplication"
    obj = a.work/("constructor.o" if app else object_name("AppKit/NSWindow.m"))
    flags = ["-iquote", str(orig.parent), f"-ffile-prefix-map={a.src}=/tirol-src",
             f"-ffile-prefix-map={a.work}=/tirol-work"]
    if app:
        flags.append("-DDARLING")
    shim = None if app else str(HERE/"shim/tirol_appkit_shim.h")
    cmd = measure.command(str(a.src), str(a.work), profile, shim, "clang", str(temp),
                          str(obj), flags + headers)
    subprocess.run(cmd, check=True)
    return obj


def run(a):
    require("Ghostty", digest(a.thin), probe.PIN["sha256"])
    parent = a.forward/"AppKit"
    require("forwarding variant", digest(parent),
            "3228f3f0394da16c33c923962f5ae825958b89eebfb10f3a52ab6ac05e826f94")
    a.work.mkdir()
    profile = measure.load("profile.json")
    headers = measure.header_map(str(a.src), str(a.work), profile)
    replace = {p.name: p for p in (rebuild(a, n, headers, profile) for n in EDITS)}
    omit = {object_name("AppKit/NSOpenGL/NSOpenGL" + part + ".m")
            for part in ("Context", "Drawable", "Options", "PixelBuffer", "PixelFormat", "View")}
    original = list(map(Path, shlex.split((a.forward/"AppKit.inputs").read_text())))
    objects = [replace.get(p.name, p) for p in original if p.name not in omit]
    require("object count", (len(original), len(objects), set(replace.values()) <= set(objects)),
            (397, 391, True))
    (a.work/"AppKit.inputs").write_text(shlex.join(map(str, objects)) + "\n")
    ui = a.work/"UIFoundation"
    ui.symlink_to(a.forward/"UIFoundation")
    _, direct, binds = diagnostic(a.work, AK, objects, ["-reexport_library", ui], ("45", "1499.11"))
    old = set(probe.chained(parent.read_bytes()))
    gl = {n for n, _, _ in old if n.startswith(("_CGL", "__CGL")) or n == "_glViewport"}
    require("GL references", len(gl), 20)
    removed = gl | {"_CFNotificationCenterGetLocalCenter", "_CFNotificationCenterRemoveObserver",
                    "_OBJC_CLASS_$_CGSubWindow", "__CGSAddWindowSurface",
                    "__CGSRemoveWindowSurface", "__CGSSetWindowSurfaceSize"}
    require("remaining bindings", sorted(binds), sorted(b for b in old if b[0] not in removed))
    previous = exports(parent)
    require("exports", digest(a.work/"AppKit.exports"),
            "515cd1c61d92f0b808d797fe8dc2c34ef89af2e696c381b6a80c0a89ddb77aac")
    require("GL-only losses", (direct - previous, len(previous - direct),
            all("NSOpenGL" in n for n in previous - direct)), (set(), 31, True))
    check.verify(a.thin.read_bytes(), a.work)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "forward", "thin", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    run(parser.parse_args())
