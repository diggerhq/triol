"""Host-only UniformTypeIdentifiers import check for the AppKit baseline."""
import argparse
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import BASE, exports
from link.check import AK, UI, appkit_sources, digest, measure, object_name, output, probe
from link.onyx import diagnostic, require, verify


UT = "/System/Library/Frameworks/UniformTypeIdentifiers.framework/Versions/A/UniformTypeIdentifiers"
API = {"_OBJC_CLASS_$_UTType", "_UTTypeHEIC"}


LS = "/System/Library/Frameworks/CoreServices.framework/Versions/A/Frameworks/LaunchServices.framework/Versions/A/LaunchServices"
LS_API = set("""_UTTypeConformsTo _UTTypeCopyAllTagsWithClass _UTTypeCopyDeclaration
_UTTypeCopyDescription _UTTypeCopyParentIdentifiers _UTTypeCopyPreferredTagWithClass
_UTTypeCreateAllIdentifiersForTag _UTTypeEqual _UTTypeIsDeclared _UTTypeIsDynamic
_kUTTypeTagSpecificationKey""".split())


def subset(a, install, units, names, version, deps):
    name = Path(install).name
    api = a.work/(name + ".api")
    api.write_text("\n".join(sorted(names)) + "\n")
    flags = ["-dead_strip", "-exported_symbols_list", api]
    (a.work/(name + ".inputs")).write_text(shlex.join(map(str, units + flags)) + "\n")
    info, public, binds = diagnostic(a.work, install, units, flags + deps, ("1", version))
    require(name, public, names)
    flat = a.work/(name + ".flat")
    expected = {
        LS: "5f29fba9704291d4dc1b1a23b31ce9d5314e2ccb93fff71e9baaf2f92538a10c",
        UT: "39722272141bfdaf18e0450df41b10d3b7a0bc1c382f6d1a9df78b007836a574",
    }
    require(name + " residual", digest(flat), expected[install])
    return info, binds, set(flat.read_text().splitlines())


def build(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    root = a.src/"darling/src/frameworks/UniformTypeIdentifiers"
    # Only the two public tag strings, without the private stub logging constructor.
    source = (root/"src/UniformTypeIdentifiers.m").read_text().splitlines()
    tags = [line for line in source if line.startswith("NSString *const UTTagClass")]
    require("tag names", [line.split()[2] for line in tags],
            ["UTTagClassFilenameExtension", "UTTagClassMIMEType"])
    constants = a.work/"tags.m"
    constants.write_text("#include <UniformTypeIdentifiers/UniformTypeIdentifiers.h>\n"
                         + "\n".join(tags) + "\n")
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    flags = [f"-ffile-prefix-map={a.src}=/tirol-src", "-DDARLING", "-I" + str(root/"include")]
    flags += measure.header_map(str(a.src), str(a.work), profile)
    (a.work/"objc4-include").mkdir()
    (a.work/"objc4-include/objc").symlink_to(a.src/"objc4/runtime")

    units = []
    for path in (root/"src/UTType.m", constants):
        obj = a.work/(path.name + ".o")
        cmd = measure.command(str(a.src), str(a.work), profile, None,
                              "clang", str(path), str(obj), flags)
        subprocess.run(cmd, check=True)
        units.append(obj)
    return units


def run(a):
    baseline = a.base/"AppKit"
    require("AppKit baseline", digest(baseline), BASE)
    a.work.mkdir()
    units = build(a)
    ls = a.types/"UTType.m.o"
    info, imports, demand = subset(a, LS, [ls, a.types/"constants.c.o"], LS_API, "1239.200.12", [])
    verify(info, imports, demand, [], weak_flat={"__CFURLSetPackageProvider", "__CFURLSetPackageTypeProvider"})
    info, imports, demand = subset(a, UT, units, API, "709", [a.work/"LaunchServices"])
    verify(info, imports, demand | LS_API, [(LS, LS_API, 11)])
    image = a.work/"UniformTypeIdentifiers"
    sections = output("llvm-objdump", "--macho", "--section-headers", image)
    require("one initializer", [line.split()[2] for line in sections
                                if "__init_offsets" in line], ["00000004"])
    objects = [a.base/("constructor.o" if n == "AppKit/NSApplication.m" else object_name(n))
               for n in appkit_sources()]
    require("AppKit objects", len(objects), 414)
    ui = a.base/"UIFoundation"
    info, direct, binds = diagnostic(a.work, AK, objects, ["-reexport_library", ui, image],
                                     ("45", "1499.11"))
    require("AppKit exports", direct, exports(baseline))
    requests = {n for n, _, _ in probe.chained(baseline.read_bytes())}
    require("UniformTypeIdentifiers imports", requests & API, API)
    verify(info, binds, requests, [(UI, exports(ui), 40), (UT, API, 2)],
           weak_flat={"__LSOpenFileOnHost"}, reexports={UI})
    print("Host only. AppKit binds two UniformTypeIdentifiers imports.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "base", "types", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    run(parser.parse_args())
