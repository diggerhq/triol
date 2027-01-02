"""Measure NSNib and archive decoder bindings in the ARM64 AppKit diagnostic."""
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
    ak = a.src/"darling-cocotron/AppKit"

    def compile_one(path):
        obj = a.work/(path.name + ".o")
        args = ["-DDARLING", f"-ffile-prefix-map={a.src}=/tirol-src"]
        args += ["-I" + str(d) for d in (root, root/"include", root/"private-include")]
        cmd = measure.command(str(a.src), str(a.work), profile, None, "clang",
                              str(path), str(obj), args + flags)
        subprocess.run(cmd, check=True)
        return obj

    nib = compile_one(ak/"nib.subproj/NSNib.m")
    # Keep only the two archive constants and magic check, never the stub initializer.
    source = root/"src/UIFoundation.m"
    require("UIFoundation source", digest(source),
            "d34b3ab115a9ddeeaf2b8b2cbf2f365fb9769159c33f828a17f4b2f9d401a633")
    lines = source.read_text().splitlines(True)
    archive = a.work/"Archive.m"
    archive.write_text("".join(lines[:25] + lines[94:110]))
    units = [compile_one(root/"src"/(n + ".m")) for n in (
        "UINibCoderValue", "UINibStringIDTable", "UINibDecoder")]
    units.append(compile_one(archive))
    (a.work/"Decoder.inputs").write_text(shlex.join(map(str, units)) + "\n")
    units.append(compile_one(root/"src/NSTextAttributeKeys.m"))
    require("archive definitions", set(output("llvm-nm", "-gjU", units[3])),
            {"_UIArchiveHeaderIdentifier", "_UIDataLooksLikeNibArchive",
             "_UIMaximumCompatibleFormatVersion"})
    ui_info, public, imports = diagnostic(a.work, UI, units, [], ("1", "547.5"))
    objects = [a.base/("constructor.o" if n == "AppKit/NSApplication.m" else object_name(n))
               for n in appkit_sources()]
    require("AppKit objects", len(objects), 414)
    info, direct, binds = diagnostic(a.work, AK, objects + [nib], ["-reexport_library", a.work/"UIFoundation"],
                                     ("45", "1499.11"))
    old = {n for n, _, _ in probe.chained(baseline.read_bytes())}
    new = {n for n, _, _ in binds}
    nib_names = {"_NSNibOwner", "_NSNibTopLevelObjects", "_OBJC_CLASS_$_NSNib"}
    decoder = {"_OBJC_CLASS_$_UINibDecoder", "_UIDataLooksLikeNibArchive"}
    require("new definitions", old - new, nib_names)
    require("new calls", new - old, decoder | {"_OBJC_CLASS_$_NSFormatter", "_kCFBundleNameKey"})
    require("NSNib direct", nib_names - direct, set())
    require("preserved exports", exports(baseline) - direct, set())
    require("decoder calls", (public - exports(a.base/"UIFoundation")) & new, decoder)
    verify(info, binds, new, [(UI, public, 42)], weak_flat={"__LSOpenFileOnHost"}, reexports={UI})
    verify(ui_info, imports, {n for n, _, _ in imports}, [])
    for file, sha in [
        ("UIFoundation.exports", "78497f3e5bb31bfdb4bfda1330bf7c765eec78ec39c87849894b228a21b3ab3a"),
        ("UIFoundation.flat", "e5ce84e40e1a4764bca409be7bb7d0070d1ac5901dd3c0be0dc734a07761c785"),
        ("AppKit.exports", "d6474d93edea5b3d68f41b1922f58a0526e1a572dd9c307194cdc7f564d6f09d"),
        ("AppKit.flat", "01ac66b5ac02c4a19b2a8e6660e4de81550c8663d4eb79a6c0d6ab9c1f79d273"),
    ]:
        require(file, digest(a.work/file), sha)
    print("Host only. Three NSNib definitions and two UIFoundation decoder bindings verified.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "base", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    run(parser.parse_args())
