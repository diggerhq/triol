"""Host-only accessibility server import check for the AppKit baseline."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import BASE, exports
from link.check import AK, UI, appkit_sources, digest, measure, object_name, output, probe
from link.onyx import diagnostic, require, verify


HI = ("/System/Library/Frameworks/ApplicationServices.framework/Versions/A/Frameworks/"
      "HIServices.framework/Versions/A/HIServices")
LS = ("/System/Library/Frameworks/CoreServices.framework/Versions/A/Frameworks/"
      "LaunchServices.framework/Versions/A/LaunchServices")
CHECKIN = {"__LSCheckInAccessibilityPort"}
API = set("""_AXServerCreateElement _AXServerElementDestroyed _AXServerGetToken
_AXServerIsObserved _AXServerPostNotificationWithUserInfo _AXServerStart
_AXUIElementGetTypeID _AXValueCreate _AXValueGetTypeID _AXValueGetValue""".split())
LOCAL = set("""_NSAccessibilityPostNotificationWithUserInfo __NSAccessibilityCellValueChanged
__NSAccessibilityFirstResponderChanged __NSAccessibilityGetFrame
__NSAccessibilityIsImplementedByAppKit __NSAccessibilityStartServer
__NSAccessibilityValueIsObserved""".split())


def build(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    root = a.src/"darling/src/frameworks/ApplicationServices/HIServices"
    names = ("AXTextMarker", "AXTextAttributes", "AXUIElement", "AXCodec", "AXRequests",
             "AXNotifications", "AXTransport", "AXValue")
    profile = measure.load("profile.json")
    flags = [f"-ffile-prefix-map={a.src}=/tirol-src", "-DDARLING"]
    flags += measure.header_map(str(a.src), str(a.work), profile)

    def compile_one(path):
        obj = a.work/(path.name + ".o")
        cmd = measure.command(str(a.src), str(a.work), profile, None,
                              "clang", str(path), str(obj), flags)
        subprocess.run(cmd, check=True)
        return obj

    server = compile_one(a.src/"darling-cocotron/AppKit/NSAccessibilityServer.m")
    profile["appkit"]["prefix"] = []
    with ThreadPoolExecutor(a.jobs) as pool:
        launch = a.src/"darling/src/frameworks/CoreServices/src/LaunchServices"
        ls = [launch/"LSAccessibility.c", launch/"LSDMach.c"]
        units = list(pool.map(compile_one, ls + [root/"src"/(n + ".c") for n in names]))
        return server, units[:2], units[2:]


def provider(work, install, version, units, names, deps):
    name = Path(install).name
    api = work/(name + ".api")
    api.write_text("\n".join(sorted(names)) + "\n")
    flags = ["-dead_strip", "-exported_symbols_list", api]
    (work/(name + ".inputs")).write_text(shlex.join(map(str, units + flags)) + "\n")
    info, public, imports = diagnostic(work, install, units, flags + deps, ("1", version))
    require(name, public, names)
    flat = work/(name + ".flat")
    expected = {
        LS: "f6650183a572ae435e891a19161e5743d89320fda37a7cfa733b12fa326471e7",
        HI: "5ff5f7c2344ca24c2c8a4517f6cc608eb046d5474413f7bed5fde5d90d72556b",
    }
    require(name + " residual", digest(flat), expected[install])
    return info, imports, set(flat.read_text().splitlines())


def run(a):
    baseline = a.base/"AppKit"
    require("AppKit baseline", digest(baseline), BASE)
    a.work.mkdir()
    server, launch, units = build(a)
    info, imports, demand = provider(a.work, LS, "1239.200.12", launch, CHECKIN, [])
    verify(info, imports, demand, [])
    info, imports, demand = provider(a.work, HI, "628", units, API, [a.work/"LaunchServices"])
    verify(info, imports, demand | CHECKIN, [(LS, CHECKIN, 1)])
    image = a.work/"HIServices"
    objects = [a.base/("constructor.o" if n == "AppKit/NSApplication.m" else object_name(n))
               for n in appkit_sources()]
    require("AppKit objects", len(objects), 414)
    ui = a.base/"UIFoundation"
    info, direct, binds = diagnostic(a.work, AK, objects + [server], ["-reexport_library", ui, image],
                                     ("45", "1499.11"))
    old = {n for n, _, _ in probe.chained(baseline.read_bytes())}
    new = {n for n, _, _ in binds}
    require("server definitions", old - new, LOCAL)
    runtime = set("""_CFArrayGetTypeID _CFDateGetAbsoluteTime _CFDateGetTypeID
        _kCFTypeDictionaryKeyCallBacks _objc_destroyWeak _objc_initWeakOrNil
        _objc_loadWeakRetained _pthread_main_np""".split())
    require("new dependencies", new - old, API | runtime)
    require("retained exports", exports(baseline) - direct, set())
    require("AppKit exports", digest(a.work/"AppKit.exports"),
            "f496127dbf32f4bfecc379a448938438dfe8d6af4f7caf8add95c00fc2ce93f2")
    verify(info, binds, new, [(UI, exports(ui), 40), (HI, API, 10)],
           weak_flat={"__LSOpenFileOnHost"}, reexports={UI})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "base", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    parser.add_argument("--jobs", type=int, default=4)
    run(parser.parse_args())
