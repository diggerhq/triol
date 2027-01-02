"""Measure collection layout bindings in the ARM64 AppKit diagnostic."""
import argparse
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import BASE, exports
from link.check import AK, UI, appkit_sources, digest, measure, object_name, output, probe
from link.onyx import diagnostic, require, verify


def run(a):
    baseline = a.base/"AppKit"
    require("AppKit baseline", digest(baseline), BASE)
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    a.work.mkdir()
    profile = measure.load("profile.json")
    flags = measure.header_map(str(a.src), str(a.work), profile)
    root = a.src/"darling/src/private-frameworks/UIFoundation"

    def compile_one(path):
        obj = a.work/(path.name + ".o")
        args = ["-DDARLING", f"-ffile-prefix-map={a.src}=/tirol-src"]
        args += ["-I" + str(d) for d in (root, root/"include", root/"private-include")]
        cmd = measure.command(str(a.src), str(a.work), profile, None, "clang",
                              str(path), str(obj), args + flags)
        subprocess.run(cmd, check=True)
        return obj

    source = root/"src/NSCollectionViewFlowLayout.m"
    require("flow source", digest(source),
            "759aa135e78655286ecc053a6ce91ed483c03111918a2b881fd83eae0fa6480f")
    lines = source.read_bytes().splitlines(keepends=True)
    # Drop three private setter/getter pairs whose behaviour is unknown.
    flow = a.work/source.name
    flow.write_bytes(b"".join(lines[:325] + lines[354:]))
    names = ("NSTextAttributeKeys", "NSCollectionViewLayout", "NSCollectionViewLayoutAttributes",
             "NSCollectionViewLayoutInvalidationContext", "NSCollectionViewFlowLayoutInvalidationContext")
    units = [compile_one(root/"src"/(name + ".m")) for name in names] + [compile_one(flow)]
    (a.work/"UIFoundation.inputs").write_text(shlex.join(map(str, units)) + "\n")
    ui_info, public, imports = diagnostic(a.work, UI, units, [], ("1", "547.5"))
    objects = [a.base/("constructor.o" if n == "AppKit/NSApplication.m" else object_name(n))
               for n in appkit_sources()]
    require("AppKit objects", len(objects), 414)
    info, direct, binds = diagnostic(a.work, AK, objects, ["-reexport_library", a.work/"UIFoundation"],
                                     ("45", "1499.11"))
    old = {n for n, _, _ in probe.chained(baseline.read_bytes())}
    selectors = set((a.work/"UIFoundation").read_bytes().split(b"\0"))
    required = {b"prepareLayout", b"layoutAttributesForElementsInRect:", b"scrollDirection"}
    excluded = {b"_singleColumnOrRow", b"_setSingleColumnOrRow:", b"_collapsesSectionsToFirstItem",
                b"_setCollapsesSectionsToFirstItem:", b"_rowAlignmentsOptions", b"_setRowAlignmentsOptions:"}
    require("layout selectors", required - selectors, set())
    require("private accessors", excluded & selectors, set())
    require("layout imports", (public - exports(a.base/"UIFoundation")) & old,
            {"_OBJC_CLASS_$_NSCollectionViewFlowLayout", "_OBJC_CLASS_$_NSCollectionViewLayout",
             "_OBJC_METACLASS_$_NSCollectionViewLayout"})
    require("UIFoundation exports", digest(a.work/"UIFoundation.exports"),
            "bea6e85f73087151c280a2c6ad0efc54380733d6fc3b614f2cc590938061dd31")
    require("UIFoundation imports", digest(a.work/"UIFoundation.flat"),
            "420d50e7cc20a2d5356753404870af1dbc0acc28649eba02cd92d359de45afad")
    require("AppKit exports", direct, exports(baseline))
    verify(info, binds, old, [(UI, public, 43)], weak_flat={"__LSOpenFileOnHost"}, reexports={UI})
    verify(ui_info, imports, {n for n, _, _ in imports}, [])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "base", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    run(parser.parse_args())
