"""Host-only pasteboard import check for the AppKit baseline."""
import argparse
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.accessibility import HI
from link.apple_events import CC
from link.appkit import BASE, exports
from link.check import AK, UI, appkit_sources, digest, measure, object_name, output, probe
from link.onyx import diagnostic, require, verify


API = {"_PasteboardCopyItemFlavorData", "_PasteboardCreate", "_PasteboardSynchronize"}


def build(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    root = a.src/"darling/src/frameworks/ApplicationServices/HIServices"
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    flags = [f"-ffile-prefix-map={a.src}=/tirol-src", "-DDARLING",
             "-I" + str(root/"include")]
    flags += measure.header_map(str(a.src), str(a.work), profile)
    obj = a.work/"Pasteboard.c.o"
    cmd = measure.command(str(a.src), str(a.work), profile, None,
                          "clang", str(root/"src/Pasteboard.c"), str(obj), flags)
    subprocess.run(cmd, check=True)
    dar = a.src/"darling"
    sub = "src/external/libcxx"
    require("libcxx", output("git", "-C", dar/sub, "rev-parse", "HEAD"),
            output("git", "-C", dar, "rev-parse", "HEAD:" + sub))
    script = dar/"src/frameworks/CoreServices/src/CarbonCore/Script.cpp"
    helper = a.work/"Script.cpp.o"
    cmd = measure.command(str(a.src), str(a.work), profile, None, "clang", str(script),
                          str(helper), ["-isystem", str(dar/sub/"include"), "-std=c++14"] + flags)
    subprocess.run(cmd, check=True)
    return helper, obj


def run(a):
    baseline = a.base/"AppKit"
    require("AppKit baseline", digest(baseline), BASE)
    a.work.mkdir()
    residual = {
        CC: "2cf62899c94e19e5e9ae49c2223e387ae10c8ebf5db21d850400ab8c0a961ba7",
        HI: "6925fb6940ac324b4c4c5d9968799035e01b966e5db127a2f9105ebe11c7b7a7",
    }
    helper, board = build(a)
    script = {"_GetScriptManagerVariable"}
    for install, version, obj, names, deps in [
            (CC, "945", helper, script, []), (HI, "628", board, API, [a.work/"CarbonCore"])]:
        name = Path(install).name
        api = a.work/(name + ".api")
        api.write_text("\n".join(sorted(names)) + "\n")
        units = [obj, "-dead_strip", "-exported_symbols_list", api, *deps]
        (a.work/(name + ".inputs")).write_text(shlex.join(map(str, units)) + "\n")
        info, public, imports = diagnostic(a.work, install, units, [], ("1", version))
        require(name + " exports", public, names)
        require(name + " residual", digest(a.work/(name + ".flat")), residual[install])
        verify(info, imports, {n for n, _, _ in imports}, [(CC, script, 1)] if deps else [])
    image = a.work/"HIServices"
    objects = [a.base/("constructor.o" if n == "AppKit/NSApplication.m" else object_name(n))
               for n in appkit_sources()]
    require("AppKit objects", len(objects), 414)
    ui = a.base/"UIFoundation"
    info, direct, binds = diagnostic(a.work, AK, objects, ["-reexport_library", ui, image],
                                     ("45", "1499.11"))
    require("AppKit exports", direct, exports(baseline))
    before = list(probe.chained(baseline.read_bytes()))
    requests = {n for n, _, _ in before}
    require("pasteboard calls", sorted(row for row in before if row[0] in API),
            sorted((n, -2, False) for n in API))
    require("only pasteboard bindings change", sorted(binds),
            sorted((n, 2 if n in API else o, weak) for n, o, weak in before))
    verify(info, binds, requests, [(UI, exports(ui), 40), (HI, API, 3)],
           weak_flat={"__LSOpenFileOnHost"}, reexports={UI})
    print("Host only. AppKit binds 3 HIServices imports.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "base", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    run(parser.parse_args())
