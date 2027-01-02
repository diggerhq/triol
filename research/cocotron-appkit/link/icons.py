"""Measure classic icon bindings in the ARM64 AppKit diagnostic."""
import argparse
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import BASE, exports
from link.check import AK, UI, appkit_sources, digest, measure, object_name, output, probe
from link.onyx import diagnostic, require, verify


TYPES = """
_LSCopyApplicationURLsForBundleIdentifier
_LSCopyApplicationURLsForURL
_LSCopyDefaultApplicationURLForContentType
_LSCopyDefaultApplicationURLForURL
_LSFindApplicationForInfo
_LSSetDefaultHandlerForURLScheme
_LSSetDefaultRoleHandlerForContentType
_UTTypeConformsTo
_UTTypeCopyDescription
_UTTypeCopyPreferredTagWithClass
_UTTypeCreateAllIdentifiersForTag
_UTTypeCreatePreferredIdentifierForTag
__kLSOpenOptionBackgroundLaunchKey
_kUTTagClassFilenameExtension
_kUTTypeApplication
_kUTTypeArchive
_kUTTypeAudio
_kUTTypeDirectory
_kUTTypeDiskImage
_kUTTypeImage
_kUTTypeMovie
_kUTTypeText
_kUTTypeVolume
""".split()


FILE_API = ["_FSCloseFork", "_FSGetCatalogInfo", "_FSGetForkSize", "_FSGetResourceForkName",
            "_FSOpenFork", "_FSPathMakeRef", "_FSReadFork", "_FSRefMakePath",
            # Private C++ overload consumed by LaunchServices.cpp.
            "__Z13FSRefMakePathPK5FSRefRNSt3__112basic_stringIcNS2_11char_traitsIcEENS2_9allocatorIcEEEE"]


FMDB = "/System/Library/PrivateFrameworks/FMDB.framework/Versions/A/FMDB"
QUEUE = "_OBJC_CLASS_$_FMDatabaseQueue"


HOST_OPEN = {"__LSIsHostOpenURL", "__LSOpenFileOnHost", "__LSOpenURLOnHost"}


def local_source(path, work):
    """Route documents, folders and schemes through the registered handlers."""
    source = path.read_text()
    if path.name == "LaunchServices.c":
        require("URL dispatch source", digest(path),
                "fc8800ce9479365cacabacd4899d58a88aaeab08c686e1f763d4a0f305be1707")
        # Keep explicit application launches and the common item batching path.
        for start, end in [
            ('#include "LSHostOpen.h"', "\n"),
            ("static Boolean is_folder_without_handler(", "OSStatus LSOpenFromURLSpec("),
            ("\t\t\telse if (is_folder_without_handler(url))", "\t\t\telse\n"),
            ("\t\telse if (_LSIsHostOpenURL(url))", "\t\telse\n"),
        ]:
            i = source.index(start)
            source = source[:i] + source[source.index(end, i):]
    else:
        require("XDG helper source", digest(path),
                "9bf4069bc871960dc2ac9f2eb82eb6439197ea2af3f2b1c38e6f1bfdbb6294a4")
        # Unused helpers still install C++ initializers for two command paths.
        source = source[:source.index("namespace\n{")] + source[source.index("// in FileManager.cpp"):]
    target = work/path.name
    target.write_text(source)
    return target


def run(a):
    if a.local_handlers:
        a.fmdb = True
    if a.fmdb:
        a.files = True
    files = ["FileManager.cpp", "Files.cpp"] if a.files else []
    if a.files:
        a.open = True
    if a.open:
        a.types = True
    types = TYPES if a.types else []
    if a.open:
        types = types + ["_LSOpenApplication", "_LSOpenFromURLSpec", "_LSOpenURLsWithRole",
                         "_LSRegisterURL", "__LSOpenFromURLSpecWithInitialEvent"]
    baseline = a.base/"AppKit"
    require("AppKit baseline", digest(baseline), BASE)
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    a.work.mkdir()
    profile = measure.load("profile.json")
    flags = measure.header_map(str(a.src), str(a.work), profile)
    dar = a.src/"darling"
    libcxx = "src/external/libcxx"
    require("libcxx", output("git", "-C", dar/libcxx, "rev-parse", "HEAD"),
            output("git", "-C", dar, "rev-parse", "HEAD:" + libcxx))
    root = dar/"src/frameworks"
    profile["appkit"]["prefix"] = []
    extras = []
    if a.types:
        for name in ["fmdb", "sqlite"] + (["libtrace"] if a.open else []):
            sub = "src/external/" + name
            require(name, output("git", "-C", dar/sub, "rev-parse", "HEAD"),
                    output("git", "-C", dar, "rev-parse", "HEAD:" + sub))
        flags = ["-I" + str(dar/"src/external/fmdb/src"), "-I" + str(dar/"src/external/sqlite")] + flags
        extras = ["constants.c", "LSInfo.m", "UTType.m"]
    if a.open:
        extras += ["LaunchServices.c", "LSOpen.m", "LSClassic.c", "LaunchServices.cpp"]
    sources = ["CoreServices/src/CarbonCore/MacMemory.cpp",
               "CoreServices/src/CarbonCore/MacRecordHeap.c",
               "CoreServices/src/LaunchServices/IconsCore.c",
               "ApplicationServices/HIServices/src/IconRefs.c"]
    sources += ["CoreServices/src/CarbonCore/" + f for f in files]
    db = ["FMDatabase.m", "FMDatabaseAdditions.m", "FMDatabaseQueue.m", "FMResultSet.m"] if a.fmdb else []
    sources += ["../external/fmdb/src/fmdb/" + f for f in db]
    for rel in sources + ["CoreServices/src/LaunchServices/" + f for f in extras]:
        path = root/rel
        obj = a.work/(path.name + ".o")
        args = ["-DDARLING", f"-ffile-prefix-map={a.src}=/tirol-src"]
        if path.suffix == ".cpp":
            if path.name == "LaunchServices.cpp":
                args += ["-DU_SHOW_CPLUSPLUS_API=1", "-DU_USING_ICU_NAMESPACE=1"]
            args += ["-isystem", str(dar/"src/external/libcxx/include"),
                     "-std=c++17" if path.name == "LaunchServices.cpp" else "-std=c++14"]
        if a.local_handlers and path.name in ("LaunchServices.c", "LaunchServices.cpp"):
            args += ["-iquote", str(path.parent), f"-ffile-prefix-map={a.work}=/tirol-local"]
            path = local_source(path, a.work)
        cmd = measure.command(str(a.src), str(a.work), profile, None, "clang",
                              str(path), str(obj), args + flags)
        subprocess.run(cmd, check=True)

    paths, public = {}, {}
    residual = {
        "CarbonCore": "00a9a63697ff33433edc76ac5b917c97be764867cef6abee9ded56f144c18801",
        "LaunchServices": "8ec10068ee294f76c3fc539dac9af5e664d080ffbd50964c54b16da6dd522dfb",
        "HIServices": "080f095e40764ca167840b83977e2904b8b239cd5be28da26b5d7dc436ceb399",
        "AppKit": "860db20441677d72a88807970dc29e6d8b84e676fa4859c8963fbc898781025c",
    }

    if a.types:
        residual.update(
            LaunchServices="e8087e783adf43658003df806dad4b285500e6116717ffabf70f2eec77b1d900",
            AppKit="cc7241e5db91a9fab17163cdc86e2c70120906ae2b6c9f1b885f16643f3edf0e",
        )

    if a.open:
        residual.update(
            LaunchServices="f3aa3c768efbfdf19be9024bb456d1bcc038957d64a18b8013d36131a8337b62",
            AppKit="f7b48ffaf96cf840f56e06f520459dc08deff4b9d7c77698598a2effe747a347",
        )

    if a.files:
        residual.update(
            CarbonCore="78d24374acd97badd6782bc180e009a3ed1436e54e1d818122be1ed738041219",
            LaunchServices="505eb266474112fd7274d640767637b5d07ae7538ba9b4a67c9e313b80e277e6",
            AppKit="9e0f6a1715e65120bee1d1a9c21cecd3dba99b1ff9ab1a3ea02c6d20f379279f",
        )

    if a.fmdb:
        residual.update(
            FMDB="fbde867a84f98565f7d5e93c2b5e08ae79e905ad584dbfa8405bdc6059e863db",
            LaunchServices="55d10463376ef922c4eeb95b21cddf788cbd84b9449b30ad2525940d31332ebe",
        )

    if a.local_handlers:
        residual["LaunchServices"] = "c39be427f1943517987461227025b02be80a1651760afc29b1de667eb96a288c"

    def provider(parent, name, version, names, sources, deps):
        install = FMDB if name == "FMDB" else f"/System/Library/Frameworks/{parent}.framework/Versions/A/Frameworks/{name}.framework/Versions/A/{name}"
        api = a.work/(name + ".api")
        api.write_text("\n".join(sorted(names)) + "\n")
        units = [a.work/(s + ".o") for s in sources]
        args = ["-dead_strip", "-exported_symbols_list", api, *[paths[d] for d in deps]]
        (a.work/(name + ".inputs")).write_text(shlex.join(map(str, units + args)) + "\n")
        info, symbols, imports = diagnostic(a.work, install, units, args, ("1", version))
        require(name, symbols, set(names))
        paths[install] = a.work/name
        public[install] = symbols
        if a.local_handlers and name == "LaunchServices":
            require("host open imports", {n for n, _, _ in imports} & HOST_OPEN, set())
            require("XDG paths", b"/usr/bin/xdg-" in paths[install].read_bytes(), False)
        require(name + " residual", digest(a.work/(name + ".flat")), residual[name])
        weak = set()
        if a.types and name == "LaunchServices":
            weak = {"__CFURLSetPackageProvider", "__CFURLSetPackageTypeProvider"}
            require("unused role handler stub", b"LSCopyAllRoleHandlersForContentType STUB"
                    in paths[install].read_bytes(), False)
        bound = {n for n, o, _ in imports if o > 0}
        verify(info, imports, {n for n, _, _ in imports}, [(d, public[d], deps[d]) for d in deps], weak_flat=weak)
        if name == "LaunchServices" and a.files:
            require("file manager bindings", bound, set(FILE_API) | ({QUEUE} if a.fmdb else set()))
        if name == "HIServices":
            require("icon family helpers", bound,
                    {"_NewHandle", "__LSIconRefCopyContent"})
        return install

    carbon = provider("CoreServices", "CarbonCore", "945",
                      ["_GetHandleSize", "_DisposeHandle", "_NewHandle"] + (FILE_API if a.files else []),
                      ["MacMemory.cpp", "MacRecordHeap.c"] + files, {})
    dependencies = {carbon: len(FILE_API)} if a.files else {}
    if a.fmdb:
        dependencies[provider(None, "FMDB", "1", [QUEUE], db, {})] = 1
    launch = provider("CoreServices", "LaunchServices", "1239.200.12",
                      ["_ReleaseIconRef", "_GetIconRefFromIconFamilyPtr", "__LSIconRefCopyContent"] + types,
                      ["IconsCore.c"] + extras, dependencies)
    hi = provider("ApplicationServices", "HIServices", "628",
                  ["_IconRefToIconFamily"], ["IconRefs.c"], {carbon: 1, launch: 1})
    objects = [a.base/("constructor.o" if n == "AppKit/NSApplication.m" else object_name(n))
               for n in appkit_sources()]
    require("AppKit objects", len(objects), 414)
    ui = a.base/"UIFoundation"
    info, direct, binds = diagnostic(a.work, AK, objects, ["-reexport_library", ui, paths[carbon], paths[launch], paths[hi]],
                                     ("45", "1499.11"))
    require("AppKit exports", direct, exports(baseline))
    requests = {n for n, _, _ in probe.chained(baseline.read_bytes())}
    workspace = a.base/object_name("AppKit/MacWorkspace.m")
    calls = set(output("llvm-nm", "-ju", workspace))
    expected = {"_GetHandleSize", "_DisposeHandle", "_ReleaseIconRef",
                "_GetIconRefFromIconFamilyPtr", "_IconRefToIconFamily"}
    if a.files:
        expected.add("_FSRefMakePath")
    if a.types:
        require("MacWorkspace disk image import", "_kUTTypeDiskImage" in calls, True)
    if a.open:
        require("MacWorkspace URL launch", "_LSOpenFromURLSpec" in calls, True)
    require("MacWorkspace icon calls", (calls & set.union(*public.values())) - set(types), expected)
    require("AppKit icon calls", requests & set.union(*public.values()), expected | set(types))
    require("AppKit residual", digest(a.work/"AppKit.flat"), residual["AppKit"])
    verify(info, binds, requests, [(UI, exports(ui), 40), (carbon, public[carbon], 3 if a.files else 2),
                                  (launch, public[launch], 2 + len(types)), (hi, public[hi], 1)],
           weak_flat={"__LSOpenFileOnHost"}, reexports={UI})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "base", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    parser.add_argument("--types", action="store_true")
    parser.add_argument("--open", action="store_true")
    parser.add_argument("--files", action="store_true")
    parser.add_argument("--fmdb", action="store_true")
    parser.add_argument("--local-handlers", action="store_true")
    run(parser.parse_args())
