"""Host-only PrintCore import check for the AppKit baseline."""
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


PC = ("/System/Library/Frameworks/ApplicationServices.framework/Versions/A/Frameworks/"
      "PrintCore.framework/Versions/A/PrintCore")
API = set("""_PMCopyPageFormat _PMCreatePageFormat _PMCreatePageFormatWithPMPaper
_PMCreatePrintSettings _PMCreateSession _PMGetCollate _PMGetCopies _PMGetFirstPage
_PMGetLastPage _PMGetOrientation _PMGetPageFormatPaper _PMGetScale
_PMGetUnadjustedPageRect _PMGetUnadjustedPaperRect _PMPaperCreateCustom
_PMPaperCreateLocalizedName _PMPaperGetHeight _PMPaperGetWidth
_PMPrintSettingsSetJobName _PMPrinterGetPaperList _PMRelease
_PMSessionBeginCGDocumentNoDialog _PMSessionBeginPageNoDialog
_PMSessionCopyDestinationLocation _PMSessionDefaultPageFormat
_PMSessionDefaultPrintSettings _PMSessionEndDocumentNoDialog _PMSessionEndPageNoDialog
_PMSessionGetCGGraphicsContext _PMSessionGetCurrentPrinter
_PMSessionGetDestinationType _PMSessionSetDestination _PMSessionValidatePageFormat
_PMSetCollate _PMSetCopies _PMSetFirstPage _PMSetLastPage _PMSetOrientation
_PMSetScale""".split())


def build(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    root = a.src/"darling/src/frameworks/ApplicationServices/PrintCore"
    names = ("PMPageFormat.c", "PMPaper.c", "PMPrintSettings.c", "PMSession.c")
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    flags = [f"-ffile-prefix-map={a.src}=/tirol-src", "-DDARLING", "-DDARLING_NO_OS_LOG",
             "-I" + str(root/"include")]
    flags += measure.header_map(str(a.src), str(a.work), profile)
    (a.work/"objc4-include").mkdir()
    (a.work/"objc4-include/objc").symlink_to(a.src/"objc4/runtime")

    def compile_one(name):
        obj = a.work/(name + ".o")
        cmd = measure.command(str(a.src), str(a.work), profile, None,
                              "clang", str(root/"src"/name), str(obj), flags)
        subprocess.run(cmd, check=True)
        return obj

    with ThreadPoolExecutor(a.jobs) as pool:
        return list(pool.map(compile_one, names))


def run(a):
    baseline = a.base/"AppKit"
    require("AppKit baseline", digest(baseline), BASE)
    a.work.mkdir()
    units = build(a)
    api = a.work/"PrintCore.api"
    api.write_text("\n".join(sorted(API)) + "\n")
    units.extend(["-dead_strip", "-exported_symbols_list", api])
    (a.work/"PrintCore.inputs").write_text(shlex.join(map(str, units)) + "\n")
    info, public, imports = diagnostic(a.work, PC, units, [], ("1", "503.8"))
    require("PrintCore exports", public, API)
    require("PrintCore residual", digest(a.work/"PrintCore.flat"),
            "55222ad0c5423cca6c22d705756de612aea7f129442b275bdf50834d03612d05")
    demand = {n for n, _, _ in imports}
    verify(info, imports, demand, [])
    image = a.work/"PrintCore"
    objects = [a.base/("constructor.o" if n == "AppKit/NSApplication.m" else object_name(n))
               for n in appkit_sources()]
    require("AppKit objects", len(objects), 414)
    ui = a.base/"UIFoundation"
    info, direct, binds = diagnostic(a.work, AK, objects, ["-reexport_library", ui, image],
                                     ("45", "1499.11"))
    require("AppKit exports", direct, exports(baseline))
    before = list(probe.chained(baseline.read_bytes()))
    requests = {n for n, _, _ in before}
    require("print calls", sorted(row for row in before if row[0] in API),
            sorted((n, -2, False) for n in API))
    require("only print bindings change", sorted(binds),
            sorted((n, 2 if n in API else o, weak) for n, o, weak in before))
    require("PrintCore imports", requests & public, API)
    verify(info, binds, requests, [(UI, exports(ui), 40), (PC, public, 39)],
           weak_flat={"__LSOpenFileOnHost"}, reexports={UI})
    print("Host only. AppKit binds 39 PrintCore imports.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "base", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    parser.add_argument("--jobs", type=int, default=4)
    run(parser.parse_args())
