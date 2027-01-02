"""Check the Apple Event bindings of the pinned ARM64 HIToolbox and AppKit builds."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link import hitoolbox
from link.appkit import exports
from link.check import AK, digest, measure, output, probe
from link.onyx import diagnostic, require, verify

ROOT = "/System/Library/Frameworks/CoreServices.framework/Versions/A/Frameworks/"
CC = ROOT + "CarbonCore.framework/Versions/A/CarbonCore"
AE = ROOT + "AE.framework/Versions/A/AE"
CARBON = set("""_GetHandleSize _DisposeHandle _NewHandle _CarbonCoreSetKeyboardLayoutProvider
_CoreEndianFlipData _FSNewAlias _FSResolveAlias _HLock _PtrToHand __MixedModeCallable
__RecordDisposeMMHandle __RecordDisposePtr __RecordHandleBlockSize __RecordNewMMHandle
__RecordNewPtr""".split())
EVENTS = set("""_AECoercePtr _AECreateAppleEvent _AECreateDesc _AEDisposeDesc _AEGetAttributePtr
_AEGetDescData _AEGetDescDataSize _AEGetEventHandler _AEGetSpecialHandler _AEInstallSpecialHandler
_AERemoveSpecialHandler _AESendMessage __AEProcessQueuedEvent __AEReceiveEvent""".split())
# Additional descriptor operations required by the LaunchServices open path.
LAUNCH_EVENTS = set("""_AECreateAppleEvent _AECreateDesc _AECreateList _AEDisposeDesc
_AEDuplicateDesc _AEFlattenDesc _AEGetAttributePtr _AEPutAttributePtr _AEPutParamDesc
_AEPutParamPtr _AEPutPtr _AESendMessage""".split())
EVENTS |= LAUNCH_EVENTS
RESOURCES = {"_GetResource", "_UCKeyTranslate"}
FLAT = {
    CC: "8e3fd8826f01cac32cb6f8adec51f6dc830b0099c1e110ac606546b9efebefe3",
    AE: "0ce98e75a8358706d4be8d1139780679985d3c7b7466a1e6b82daf37f9dc5ca9",
    hitoolbox.HI: "4186ac4b3989e888b61576f4203b08733cb49ed52715ab56f41c720993288dc4",
    AK: "dd875680f93046eac98301e8f12f6b7bf3ac50f227e4dde2c43b65d91ad7af56",
}


def build(a, extra=()):
    dar = a.src/"darling"
    libcxx = "src/external/libcxx"
    require("libcxx", output("git", "-C", dar/libcxx, "rev-parse", "HEAD"),
            output("git", "-C", dar, "rev-parse", "HEAD:" + libcxx))
    # Set up the shared header link before the compiler threads start.
    (a.work/"objc4-include").mkdir()
    (a.work/"objc4-include/objc").symlink_to(a.src/"objc4/runtime")
    profile = measure.load("profile.json")
    headers = measure.header_map(str(a.src), str(a.work), profile)
    profile["appkit"]["prefix"] = []

    def compile_one(unit):
        path = dar/"src/frameworks/CoreServices/src"/unit
        obj = a.work/(path.name + ".o")
        flags = ["-DDARLING", f"-ffile-prefix-map={a.src}=/tirol-src"]
        if path.suffix == ".cpp":
            modern = path.name in ("Resources.cpp", "ResourcesImpl.cpp", "UnicodeUtilities.cpp")
            flags += ["-isystem", str(dar/libcxx/"include"), "-std=c++17" if modern else "-std=c++14"]
        if path.name == "FileManagerVolumes.cpp":
            flags += ["-I" + str(dar/"src/external/darling-dmg/include")]
        if path.name == "UnicodeUtilities.cpp":
            flags += ["-DU_SHOW_CPLUSPLUS_API=1", "-DU_USING_ICU_NAMESPACE=1"]
        cmd = measure.command(str(a.src), str(a.work), profile, None, "clang",
                              str(path), str(obj), flags + headers)
        subprocess.run(cmd, check=True)
        return obj

    carbon = ["CarbonCore/" + n for n in ("MixedModeCallable.c", "CoreEndian.cpp",
                                          "Aliases.cpp", "Script.cpp")]
    if a.resources:
        carbon += ["CarbonCore/" + n for n in ("Resources.cpp", "ResourcesImpl.cpp",
                                               "UnicodeUtilities.cpp", "FileManager.cpp", "Files.cpp")]
    carbon += ["CarbonCore/" + n for n in extra]
    events = ["AE/AEDescriptors.c", "AE/AEEvents.c", "LaunchServices/LSDMach.c"]
    with ThreadPoolExecutor(4) as pool:
        return list(pool.map(compile_one, carbon)), list(pool.map(compile_one, events))


def check_delta(before, after, first, counts, carbon=CARBON):
    expected = list(before)
    for ordinal, (names, count) in enumerate(zip((carbon, EVENTS), counts), first):
        found = {n for n, o, weak in expected if o == -2 and not weak and n in names}
        require("new bindings", len(found), count)
        expected = [(n, ordinal if n in found else o, weak) for n, o, weak in expected]
    require("consumer ordinals", sorted(after), sorted(expected))


def run(a):
    w = a.work
    w.mkdir()
    baseline = w/"baseline"
    # Generate both input lists locally and validate the unchanged Ghostty slice.
    hitoolbox.run(argparse.Namespace(**dict(vars(a), work=baseline)))
    require("icon CarbonCore", digest(a.icons/"CarbonCore"),
            "edb49875b6690cdcdf438e6cb5930a69dde88b0c32d10ca34eec502f948d6d2b")
    symbols = CARBON | RESOURCES if a.resources else CARBON
    residual = FLAT.copy()
    if a.resources:
        residual[CC] = "8f699e80d82a7ed1906ac20d1e0e470a660b7ac73fa426a8ff7304dfa1ba4791"
        residual[hitoolbox.HI] = "ac25ef8050970ffddb2c0bb321c8a626d86166e44912504e0e12754aa583f47d"
    extra, events = build(a)
    carbon = [a.icons/"MacMemory.cpp.o", a.icons/"MacRecordHeap.c.o", *extra]

    def link(install, inputs, version, names):
        name = Path(install).name
        (w/(name + ".inputs")).write_text(shlex.join(map(str, inputs)) + "\n")
        info, direct, binds = diagnostic(w, install, inputs, [], version)
        require(name + " exports", direct, names)
        require(name + " residual", digest(w/(name + ".flat")), residual[install])
        return info, binds

    for install, names, units, version, deps in [
            (CC, symbols, carbon, "945", []), (AE, EVENTS, events, "1", [w/"CarbonCore"])]:
        api = w/(Path(install).name + ".api")
        api.write_text("\n".join(sorted(names)) + "\n")
        inputs = [*units, "-dead_strip", "-exported_symbols_list", api, *deps]
        info, binds = link(install, inputs, ("1", version), names)
        verify(info, binds, {n for n, _, _ in binds}, [(CC, symbols, 13)] if deps else [])

    for install, version, counts in [(hitoolbox.HI, ("1", "994.6"), (6 if a.resources else 4, 10)),
                                     (AK, ("45", "1499.11"), (2, 6))]:
        old = baseline/Path(install).name
        args = shlex.split(old.with_suffix(".inputs").read_text())
        if install == AK:
            require("previous provider", args[-1], str(baseline/"HIToolbox"))
            args[-1] = w/"HIToolbox"
        info, binds = link(install, [*args, w/"CarbonCore", w/"AE"], version, exports(old))
        data = old.read_bytes()
        prior = [(d["name"], d["kind"]) for d in probe.macho.read(data)["dylibs"]]
        require("load commands", [(d["name"], d["kind"]) for d in info["dylibs"]],
                prior + [(CC, "load"), (AE, "load")])
        check_delta(probe.chained(data), binds, len(prior) + 1, counts, symbols)
    print("Host only. HIToolbox binds ten AE calls and AppKit six. All strict links failed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("src", "base", "engines", "relink", "thin", "icons", "work"):
        parser.add_argument(field, type=lambda p: Path(p).resolve())
    parser.add_argument("--resources", action="store_true")
    run(parser.parse_args())
