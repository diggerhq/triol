"""Host-only CoreData import check for the AppKit baseline."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import BASE, exports
from link.check import AK, UI, appkit_sources, digest, measure, object_name, output, probe
from link.onyx import diagnostic, require, verify
from link.strict import CF, FD, OBJC, SYSTEM

CD = "/System/Library/Frameworks/CoreData.framework/Versions/A/CoreData"
SQL = "/usr/lib/libsqlite3.0.dylib"
DEPS = [OBJC, FD, CF, SQL, SYSTEM]
CLASSES = {"_OBJC_CLASS_$_NS" + name for name in (
    "EntityDescription", "FetchRequest", "ManagedObjectContext",
    "ManagedObjectModel", "PersistentStoreCoordinator")}
OMIT = {"NSCoreDataPrivateClasses.m", "NSPersistenceUtilities.m"}


def build(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    sql = a.src/"darling/src/external/sqlite"
    require("SQLite headers", output("git", "-C", sql, "rev-parse", "HEAD"),
            ["bff9af062051b292667bc65d23e34df05d1a6a3c"])
    root = a.src/"darling-cocotron/CoreData"
    cmake = (root/"CMakeLists.txt").read_text()
    names = []
    for key in ("CoreData_sources", "CoreData_modern_sources"):
        block = cmake.split("set(" + key, 1)[1].split(")", 1)[0]
        names.extend(re.findall(r"^\s*(\w+\.m)\s*$", block, re.M))
    require("sources", (len(names), len(set(names)), OMIT - set(names)), (48, 48, set()))
    profile = measure.load("profile.json")
    flags = [f"-ffile-prefix-map={a.src}=/tirol-src", "-DDARLING"]
    flags += ["-I" + str(d) for d in (root, root/"include", sql)]
    flags += measure.header_map(str(a.src), str(a.work), profile)
    (a.work/"objc4-include").mkdir()
    (a.work/"objc4-include/objc").symlink_to(a.src/"objc4/runtime")

    def compile_one(name):
        obj = a.work/(name + ".o")
        cmd = measure.command(str(a.src), str(a.work), profile, None,
                              "clang", str(root/name), str(obj), flags)
        subprocess.run(cmd, check=True)
        return obj

    with ThreadPoolExecutor(a.jobs) as pool:
        return list(pool.map(compile_one, sorted(set(names) - OMIT)))


def check_imports(binds, demand):
    require("strict names", sorted(n for n, _, _ in binds), sorted(demand))
    require("strong two-level bindings", all(1 <= o <= len(DEPS) and not w for _, o, w in binds), True)
    require("SQLite bindings", {n for n, o, _ in binds if o == DEPS.index(SQL) + 1},
            {n for n in demand if n.startswith("_sqlite3_")})


def strict(a, units, demand, public):
    image = a.work/"CoreData.strict"
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "11", "11",
                    "-dylib", "-fixup_chains", "-no_uuid", "-adhoc_codesign", "-install_name",
                    CD, "-compatibility_version", "1", "-current_version", "752", *units,
                    "-Z", "-syslibroot", a.sdk, *[a.sdk/n.lstrip("/") for n in DEPS],
                    "-o", image], check=True)
    raw = image.read_bytes()
    require("CoreData dependencies", [d["name"] for d in probe.macho.read(raw)["dylibs"]], DEPS)
    binds = probe.chained(raw)
    check_imports(binds, demand)
    require("strict exports", exports(image), public)
    return image


def run(a):
    baseline = a.base/"AppKit"
    require("AppKit baseline", digest(baseline), BASE)
    a.work.mkdir()
    units = build(a)
    info, public, imports = diagnostic(a.work, CD, units, [], ("1", "752"))
    require("CoreData exports", digest(a.work/"CoreData.exports"),
            "638288dba35b2ae763b0751ca390e946d2e2b88ee214c4e005e7aae062578f51")
    flat = a.work/"CoreData.flat"
    require("CoreData imports", digest(flat),
            "cd5d4e384bcdf352f2badcbd4e7fc9effd09af67be6909cadafa042f9c1c492e")
    demand = set(flat.read_text().splitlines())
    verify(info, imports, demand, [])
    image = strict(a, units, demand, public) if a.sdk else a.work/"CoreData"
    objects = [a.base/("constructor.o" if n == "AppKit/NSApplication.m" else object_name(n))
               for n in appkit_sources()]
    require("AppKit objects", len(objects), 414)
    ui = a.base/"UIFoundation"
    info, direct, binds = diagnostic(a.work, AK, objects, ["-reexport_library", ui, image],
                                     ("45", "1499.11"))
    require("AppKit exports", direct, exports(baseline))
    requests = {n for n, _, _ in probe.chained(baseline.read_bytes())}
    require("CoreData classes", requests & public, CLASSES)
    verify(info, binds, requests, [(UI, exports(ui), 40), (CD, public, 5)],
           weak_flat={"__LSOpenFileOnHost"}, reexports={UI})
    print("Host only. AppKit binds all five CoreData classes and retains 1,055 flat imports.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "base", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--sdk", type=lambda p: Path(p).resolve())
    run(parser.parse_args())
