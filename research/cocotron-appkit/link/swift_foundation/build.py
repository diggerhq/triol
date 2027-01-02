# SPDX-License-Identifier: Apache-2.0
"""Add Swift sources to the existing Darling Foundation link in scratch space."""
import argparse
import os
from pathlib import Path
import shlex
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.check import digest, output, probe

ID = "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation"
CORE = "/usr/lib/swift/libswiftCore.dylib"
SOURCE = HERE / "Localization.swift"
SLOTS = (122, 123, 473, 474, 475, 476, 566, 567, 568, 569)


def imports(thin, locale=False, uuid=False, url=False):
    probe.require_equal("Ghostty slice", digest(thin), probe.PIN["sha256"])
    data = thin.read_bytes()
    probe.require_equal("ordinal 4", probe.macho.read(data)["dylibs"][3]["name"], ID)
    entries = probe.chained(data)
    names = {n for i, (n, ordinal, weak) in enumerate(entries)
             if i in SLOTS and ordinal == 4 and not weak}
    probe.require_equal("localization imports", len(names), len(SLOTS))
    for enabled, prefix, count in [(locale, "_$s10Foundation6LocaleV", 4),
                                   (uuid, "_$s10Foundation4UUIDV", 12)]:
        if enabled:
            extra = {s for s, ordinal, weak in entries
                     if s.startswith(prefix) and ordinal == 4 and not weak}
            probe.require_equal(prefix, len(extra), count)
            names.update(extra)
    if url:
        prefixes = ("_$s10Foundation3URLV", "_$s10Foundation13URLComponentsV",
                    "_$s10Foundation17URLResourceValuesV")
        urls = {s for s, ordinal, weak in entries
                if s.startswith(prefixes) and ordinal == 4 and not weak}
        probe.require_equal("URL imports", len(urls), 41)
        names.update(urls)
    return names


ERROR_SLOTS = (*range(196, 202), 435, 436, 437, 471, 472, 621)


BRIDGE_SLOTS = (*range(562, 565), *range(581, 591), 592, 593)


def requested(thin, units, locale, errors):
    names = imports(thin, locale, "UUID.swift" in units, "URL.swift" in units)
    entries = probe.chained(thin.read_bytes())
    groups = []
    if "Bridges.swift" in units:
        groups.extend(BRIDGE_SLOTS)
    if errors:
        groups.extend(ERROR_SLOTS)
    if "DurationUnits.swift" in units:
        groups.extend((409, *range(622, 639)))
    if "String.swift" in units:
        groups.extend((*range(415, 419), *range(570, 574), *range(575, 580), 591, 608, *range(611, 621)))
    if "StringData.swift" in units:
        groups.append(574)
    if "Date.swift" in units:
        groups.extend(range(528, 546))
    if {"AttributedString.swift", "Markdown.swift"} <= units:
        groups.extend((*range(440, 462), 466, 467, 468, 477, 565, 580))
    for index in groups:
        name, ordinal, weak = entries[index]
        probe.require_equal(f"Foundation slot {index}", (ordinal, weak), (4, index in (565, 593)))
        names.add(name)
    if "DataFiles.swift" in units:
        data = {s for s, o, weak in entries if o == 4 and not weak and
                s.startswith(("_$s10Foundation4DataV", "_$s10Foundation13__DataStorageC"))}
        probe.require_equal("Data and storage", len(data), 21)
        names.update(data)
    return names


def exports(image):
    rows = output("llvm-objdump", "--macho", "--exports-trie", image)
    return {line.split()[1]: ("direct" if line.startswith("0x") else line)
            for line in rows if line.startswith(("0x", "[re-export]"))}


def link(build, src, clang, dest, additions):
    target = "src/external/foundation/Foundation_arm64"
    line = output("ninja", "-C", build, "-t", "commands", target)[-1]
    args = shlex.split(line.split("&&")[1])
    if (Path(args[0]).name != "clang" or args.count("-o") != 1 or
            args[args.index("-o")+1] != target or
            sum(x.endswith(".o") for x in args) != 280 or
            "-Wl,-dylib_install_name," + ID not in args):
        raise ValueError("unexpected Foundation link")
    args = [s.replace("/out/build", str(build)).replace("/out/src", str(src)) for s in args]
    args[0] = clang
    args[args.index("-o")+1] = dest
    subprocess.run([*args, *additions], cwd=build, check=True)
    subprocess.run([build / "src/buildtools/adhoc-sign", "--identifier=Foundation", dest], check=True)


def verify(original, image, names):
    old = probe.macho.read(original.read_bytes())
    new = probe.macho.read(image.read_bytes())
    for info in (old, new):
        probe.require_equal("Foundation install name", info["id"], ID)
    for dep in old["dylibs"]:
        if dep not in new["dylibs"]:
            raise ValueError(f"lost dependency {dep}")
    probe.require_equal("Swift core load", [d["kind"] for d in new["dylibs"]
                                            if d["name"] == CORE], ["load"])
    before, after = exports(original), exports(image)
    probe.require_equal("baseline", len(before), 2402)
    probe.require_equal("lost or redirected exports", sorted(before.items() - after.items()), [])
    probe.require_equal("unexpected original coverage", sorted(names.intersection(before)), [])
    probe.require_equal("missing direct definitions", sorted(n for n in names
                                                              if after.get(n) != "direct"), [])
    print(f"PASS {len(before)} preserved, {len(after)} total, {len(names)} direct requested imports")
    print(digest(image), image)


def underlying_flags(directory, url):
    if directory is None:
        return []
    if not directory.is_dir():
        raise ValueError(f"missing Clang Foundation directory: {directory}")
    flags = ["-I", directory, "-import-underlying-module"]
    if url:
        flags.extend(["-D", "TIROL_UNDERLYING_URL"])
    return flags


def build(a):
    units = {p.name for p in a.source}
    names = requested(a.thin, units, a.locale, a.errors)
    a.out.mkdir()
    res = a.runtime / "res"
    env = dict(os.environ, LD_LIBRARY_PATH=str(a.cache / "hostlibs"))
    swift = [a.cache / "tc/usr/bin/swiftc", "-frontend", "-target", "arm64-apple-macosx27.0",
             "-sdk", a.runtime / "sysroot", "-resource-dir", res, "-Xcc",
             f"-fmodule-map-file={res}/shims/module.modulemap", "-disable-readonly-static-objects",
             "-module-cache-path", a.out / "cache", "-disable-implicit-string-processing-module-import",
             "-parse-as-library", "-enable-library-evolution", "-module-name", "Foundation", "-O"]
    swift.extend(underlying_flags(a.underlying_module, "URL.swift" in units))
    sources = [SOURCE, *a.source]
    if a.locale or a.errors:
        swift.extend(["-I", HERE / "locale"])
    if a.locale:
        sources.append(HERE / "locale/Locale.swift")
    if a.errors:
        sources.append(HERE / "errors/Errors.swift")
        swift.extend(["-I", HERE / "errors"])
    for path in a.include:
        swift.extend(["-I", path])
    if a.data:
        # Same pinned in-memory storage, flags and copying bridge as swift_data.
        from link.swift_data import check
        data = HERE.parent / "swift_data"
        swift.extend(["-I", data / "darwin", "-I", data / "bridge", "-D", "NO_TYPED_MALLOC",
                      "-D", "DATA_LEGACY_ABI", "-D", "NO_CSHIMS"])
        for feature in check.FEATURES:
            swift.extend(["-enable-experimental-feature", feature])
        sources.extend([data / "Platform.swift", *check.sources(a.data, a.out),
                        data / "bridge/Bridge.swift"])
    obj = a.out / "Foundation.o"
    for action, dest in [("-emit-object", obj), ("-emit-module", a.out / "Foundation.swiftmodule")]:
        subprocess.run([*swift, action, *sources, "-o", dest], env=env, check=True)
    original = a.build / "src/external/foundation/Foundation_arm64"
    image = a.out / "Foundation"
    core = a.runtime / "install/lib/swift/libswiftCore.dylib"
    link(a.build, a.src, a.clang, image, [obj, core, *a.library])
    verify(original, image, names)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "runtime", "build", "src", "out"):
        parser.add_argument(key, type=lambda s: Path(s).resolve())
    parser.add_argument("--thin", required=True, type=Path)
    parser.add_argument("--clang", default="clang")
    parser.add_argument("--underlying-module", metavar="DIR", type=lambda s: Path(s).resolve(),
                        help="import a Clang module named Foundation while building the Swift overlay")
    parser.add_argument("--errors", action="store_true")
    parser.add_argument("--locale", action="store_true")
    parser.add_argument("--data", type=Path)
    for key in ("source", "include", "library"):
        parser.add_argument("--" + key, action="append", default=[], type=lambda s: Path(s).resolve())
    build(parser.parse_args())
