"""Host-only ARM64 AppKit event dependency experiment."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import BASE, COUNTS, ENGINES, REEXPORT, check_client, exports
from link.check import AK, appkit_sources, digest, measure, object_name, output, probe
from link.onyx import CG, CT, diagnostic, require, verify

HI = ("/System/Library/Frameworks/Carbon.framework/Versions/A/Frameworks/"
      "HIToolbox.framework/Versions/A/HIToolbox")
UNITS = """CarbonEventLoop.c CarbonEventQueue.c CarbonEventStream.c CarbonEventTargets.c
CarbonEvents.c CarbonEventsCore.c ClassicScreen.c ClassicText.c Controls.c HITheme.c
MacWindows.c MenuTracking.m Menus.c TextInputSources.c constants.c""".split()
NAMES = Path(__file__).with_suffix(".exports")


def build(src, work):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", src/name, "rev-parse", "HEAD"), [pin["rev"]])
    dar = src/"darling/src"
    root = dar/"frameworks/Carbon/HIToolbox"
    profile = measure.load("profile.json")
    headers = measure.header_map(str(src), str(work), profile)
    profile = dict(profile, appkit=dict(profile["appkit"], prefix=[]))
    (work/"objc4-include").mkdir()
    (work/"objc4-include/objc").symlink_to(src/"objc4/runtime")
    # Two references in an unused inline function lack prototypes under LP64.
    (work/"qd.h").write_text("#include <QD/QD.h>\nvoid SetPort(GrafPtr port);\n"
                             "void SetGDevice(GDHandle gd);\n")
    flags = ["-DDARLING", f"-ffile-prefix-map={src}=/tirol-src", "-I", root/"include",
             "-iquote", dar/"frameworks/CoreServices/src/CarbonCore", "-include", work/"qd.h"]

    def compile_one(name):
        obj = work/(name + ".o")
        cmd = measure.command(str(src), str(work), profile, None, "clang",
                              str(root/"src"/name), str(obj), flags + headers)
        subprocess.run(cmd, check=True)
        return obj

    with ThreadPoolExecutor(4) as pool:
        return sorted(pool.map(compile_one, UNITS))


LS = ("/System/Library/Frameworks/CoreServices.framework/Versions/A/Frameworks/"
      "LaunchServices.framework/Versions/A/LaunchServices")
RUNNING = {"__LSASNCreateWithPid", "__LSASNExtractHighAndLowParts", "__LSCopyApplicationArray"}
HIS = ("/System/Library/Frameworks/ApplicationServices.framework/Versions/A/Frameworks/"
       "HIServices.framework/Versions/A/HIServices")
PROCESS = {"_GetCurrentProcess", "_GetNextProcess", "_IsProcessVisible",
           "_SameProcess", "_ShowHideProcess"}


def processes(a, args, deps, before, names):
    w = a.work/"processes"
    w.mkdir()
    dar = a.src/"darling"
    sub = "src/external/libcxx"
    require("libcxx", output("git", "-C", dar/sub, "rev-parse", "HEAD"),
            output("git", "-C", dar, "rev-parse", "HEAD:" + sub))
    profile = measure.load("profile.json")
    headers = measure.header_map(str(a.src), str(w), profile)
    profile["appkit"]["prefix"] = []
    source = dar/"src/frameworks/ApplicationServices/HIServices/src/Processes.cpp"
    obj = w/"Processes.cpp.o"
    flags = ["-DDARLING", f"-ffile-prefix-map={a.src}=/tirol-src",
             "-isystem", str(dar/sub/"include"), "-std=c++17"]
    subprocess.run(measure.command(str(a.src), str(w), profile, None, "clang",
                                   str(source), str(obj), flags + headers), check=True)
    running = dar/"src/frameworks/CoreServices/src/LaunchServices/LSRunning.m"
    ls_obj = w/"LSRunning.m.o"
    subprocess.run(measure.command(str(a.src), str(w), profile, None, "clang",
                                   str(running), str(ls_obj), flags[:2] + headers), check=True)

    def provider(install, unit, symbols, version, libraries, expected):
        name = Path(install).name
        api = w/(name + ".api")
        api.write_text("\n".join(sorted(symbols)) + "\n")
        units = [unit, "-dead_strip", "-exported_symbols_list", api, *libraries]
        info, direct, binds = diagnostic(w, install, units, [], ("1", version))
        require(name, direct, symbols)
        verify(info, binds, {n for n, _, _ in binds}, expected)
        (w/(name + ".inputs")).write_text(shlex.join(map(str, units)) + "\n")

    provider(LS, ls_obj, RUNNING, "1239.200.12", [], [])
    provider(HIS, obj, PROCESS, "628", [w/"LaunchServices", deps[0]],
             [(LS, RUNNING, 3), (CG, exports(deps[0]), 2)])
    inputs = [*args, *deps, w/"HIServices"]
    info, direct, binds = diagnostic(w, HI, inputs, [], ("1", "994.6"))
    require("events", direct, names)
    require("process loads", [(d["name"], d["kind"]) for d in info["dylibs"]],
            [(p, "load") for p in (CG, CT, HIS)])
    check_delta(before, binds, PROCESS, 3)
    require("HIServices residual", digest(w/"HIServices.flat"),
            "07f48dd6f30adf8255f23053985b010db17be6a3851253fa3e32604a72b45f83")
    require("HIToolbox residual", digest(w/"HIToolbox.flat"),
            "304b00599ddf76e2482142cd474c66a407587b729eca4ea772ed518d9e847583")
    require("LaunchServices residual", digest(w/"LaunchServices.flat"),
            "25d6ad85c55c3a8bd7239eed90f76f0057842119bcb71709e7a1a2e1ae5b429b")
    (w/"HIToolbox.inputs").write_text(shlex.join(map(str, inputs)) + "\n")


def check_delta(before, after, names, ordinal=8):
    require("event imports", sorted(row for row in before if row[0] in names),
            sorted((n, -2, False) for n in names))
    require("only event ordinals change", sorted(after),
            sorted((n, ordinal if n in names else o, weak) for n, o, weak in before))


def run(a):
    require("Ghostty", digest(a.thin), probe.PIN["sha256"])
    require("original", digest(a.base/"AppKit"), BASE)
    previous = a.relink/"AppKit"
    require("combined", digest(previous),
            "413b74b7673a53c94a7e91098a303dd4584f429890b0cd362ddb06636af6e855")
    require("event list", digest(NAMES),
            "b946e92d516bacccc906a20fd9b86f99fa9f26d0f07e19466fe8203c83239c53")
    names = set(NAMES.read_text().splitlines())
    paths = {p: (a.engines if p in ENGINES else a.relink)/Path(p).name for p in COUNTS}
    for p, sha in ENGINES.items():
        require(p, digest(paths[p]), sha)
    providers = {p: exports(path) for p, path in paths.items()}
    w = a.work
    w.mkdir()
    args = ["-dead_strip", "-exported_symbols_list", NAMES, *build(a.src, w)]
    deps = [paths[CG], paths[CT]]
    info, direct, binds = diagnostic(w, HI, args, deps, ("1", "994.6"))
    require("events", direct, names)
    demand = {n for n, _, _ in binds}
    require("unused QD", demand & {"_SetPort", "_SetGDevice"}, set())
    verify(info, binds, demand, [(CG, providers[CG], 103), (CT, providers[CT], 9)])
    require("event residual", digest(w/"HIToolbox.flat"),
            "e70eacdf1520bf5dddee49159e621f68a748f7ac6e7477d39b555d8e1cab91ec")
    (w/"HIToolbox.inputs").write_text(shlex.join(map(str, args + deps)) + "\n")

    if getattr(a, "processes", False):
        processes(a, args, deps, binds, names)

    objects = [a.base/("constructor.o" if n == "AppKit/NSApplication.m" else object_name(n))
               for n in appkit_sources()]
    deps = []
    for p, path in paths.items():
        if p in REEXPORT:
            deps.append("-reexport_library")
        deps.append(path)
    deps.append(w/"HIToolbox")
    info, direct, binds = diagnostic(w, AK, objects, deps, ("45", "1499.11"))
    before = list(probe.chained(previous.read_bytes()))
    check_delta(before, binds, names)
    require("AppKit exports", direct, exports(previous))
    verify(info, binds, {n for n, _, _ in before},
           [(p, providers[p], count) for p, count in COUNTS.items()] + [(HI, names, 19)],
           weak_flat={"__LSOpenFileOnHost"}, reexports=REEXPORT)
    client = list(probe.chained(a.thin.read_bytes()))
    check_client({n for n, o, weak in client if o == 8 and not weak},
                 {n for n, o, weak in client if o == 8 and weak}, direct, providers)
    require("AppKit residual", digest(w/"AppKit.flat"),
            "d66de554c90055f2a072fd0803df38583b74e0b127450ff9ed717d5342a0bbed")
    (w/"AppKit.inputs").write_text(shlex.join(map(str, objects + deps)) + "\n")
    print("Host only. AppKit binds 19 HIToolbox names. AppKit and HIToolbox strict links failed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("src", "base", "engines", "relink", "thin", "work"):
        parser.add_argument(field, type=lambda p: Path(p).resolve())
    parser.add_argument("--processes", action="store_true")
    run(parser.parse_args())
