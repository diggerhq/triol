"""Compare classic-screen-only Carbon menus against the host event build."""
import argparse
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link import hitoolbox
from link.appkit import exports
from link.check import AK, digest, measure, probe
from link.onyx import CG, CT, diagnostic, require

MENU = "eab32808578f7858f0065eeac8d9c3f7cf9673c32844c57aaf6b0d41ab1b5659"
QUEUE = "094328e35759b865d56ad0fbe497aff8666321c05a2580fc053c327fa4fc25ef"


NATIVE = set("""_CGSAddSurface _CGSNewWindow _CGSSetSurfaceBounds _CGSSetWindowLevel
_CGSSetWindowTitle __CGSConnectionForID __CGSCreateDisplayOverlayWindowWithStyle
__CGSNativeConnectionKind __CGSNativeDisplay __CGSNativeWindowForSurfaceID
__CGSWindowSetStyle""".split())


def check_menu(before, after):
    gl = {n for n, _, _ in before if n.startswith(("_CGL", "_gl"))}
    require("GL calls", len(gl), 30)
    removed = {(n, 1, False) for n in NATIVE}
    removed.update((n, -2, False) for n in gl | {"_objc_msgSend"})
    require("only native menu bindings removed", sorted(before), sorted([*after, *removed]))


def compile_menu(src, baseline, w):
    dar = src/"darling/src"
    root = dar/"frameworks/Carbon/HIToolbox"
    path = root/"src/MenuTracking.m"
    require("menu source", digest(path), MENU)
    lines = path.read_text().splitlines(keepends=True)
    # Only screen-backed menus can be created. Drop native GL cleanup,
    # window creation and presentation in this scratch translation unit.
    lines[322:358] = []
    lines[186:279] = ["\treturn NULL;\n"]
    lines[112:122] = []
    scratch = w/path.name
    scratch.write_text("".join(lines))
    profile = measure.load("profile.json")
    headers = measure.header_map(str(src), str(w), profile)
    profile["appkit"]["prefix"] = []
    flags = ["-DDARLING", "-I", root/"include", "-iquote", root/"src",
             "-iquote", dar/"frameworks/CoreServices/src/CarbonCore",
             "-include", baseline/"qd.h", f"-ffile-prefix-map={src}=/tirol-src",
             f"-ffile-prefix-map={w}=/tirol-work"]
    obj = w/"MenuTracking.m.o"
    subprocess.run(measure.command(str(src), str(w), profile, None, "clang",
                                   str(scratch), str(obj), flags + headers), check=True)
    return obj


def run(a):
    w = a.work
    w.mkdir()
    baseline = w/"baseline"
    hitoolbox.run(argparse.Namespace(**dict(vars(a), work=baseline)))
    require("signed queue", digest(a.queue), QUEUE)
    data = a.queue.read_bytes()
    queue = {n for n, o, weak in probe.chained(data) if o == 1 and not weak}
    require("queue count", len(queue), 13)
    require("queue imports", sorted(probe.chained(data)), sorted((n, 1, False) for n in queue))
    require("queue dependency", [(d["name"], d["kind"]) for d in probe.macho.read(data)["dylibs"]],
            [(hitoolbox.HI, "load")])
    names = exports(baseline/"HIToolbox") | queue
    require("combined API", len(names), 26)
    api = w/"HIToolbox.api"
    api.write_text("\n".join(sorted(names)) + "\n")
    args = shlex.split((baseline/"HIToolbox.inputs").read_text())
    args[args.index(str(hitoolbox.NAMES))] = api
    args[args.index(str(baseline/"MenuTracking.m.o"))] = compile_menu(a.src, baseline, w)
    info, direct, binds = diagnostic(w, hitoolbox.HI, args, [], ("1", "994.6"))
    require("all events", direct, names)
    old = list(probe.chained((baseline/"HIToolbox").read_bytes()))
    require("event dependencies", [(d["name"], d["kind"]) for d in info["dylibs"]],
            [(CG, "load"), (CT, "load")])
    check_menu(old, binds)
    require("remaining imports", digest(w/"HIToolbox.flat"),
            "c2293eefa88808ee66454e5da3a9c95c88e3de8fc859ee407f03edfae60f7447")
    (w/"HIToolbox.inputs").write_text(shlex.join(map(str, args)) + "\n")
    args = shlex.split((baseline/"AppKit.inputs").read_text())
    args[args.index(str(baseline/"HIToolbox"))] = w/"HIToolbox"
    (w/"AppKit.inputs").write_text(shlex.join(map(str, args)) + "\n")
    diagnostic(w, AK, args, [], ("45", "1499.11"))
    require("AppKit", digest(w/"AppKit"), digest(baseline/"AppKit"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("src", "base", "engines", "relink", "thin", "queue", "work"):
        parser.add_argument(field, type=lambda p: Path(p).resolve())
    run(parser.parse_args())
