# SPDX-License-Identifier: Apache-2.0
"""Link strict providers in scratch. No installed images are changed."""
import hashlib
from pathlib import Path
import subprocess as sp
import sys

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here))
from prepare import prepare
from link.appkit import exports
from link.check import probe
from link.imageio import IO, NAMES
from link.strict import FD, CF, OBJC, SYSTEM
from link.uttype import UT, API

QC = "/System/Library/Frameworks/QuartzCore.framework/Versions/A/QuartzCore"
extra = {
    IO: {"_CGImageSourceDisableHardwareDecoding", "_CGImageSourceEnableRestrictedDecoding",
         "_kCGImageSourceCreateThumbnailFromImageIfAbsent", "_kCGImageSourceCreateThumbnailWithTransform"},
    UT: {"_UTTypeImage", "_UTTypeMovie"},
    QC: {"_kCAContextCIFilterBehavior"},
}


def require(label, got, want):
    if got != want:
        raise ValueError((label, got, want))


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def units(root, manifest):
    result = []
    for row in (here / manifest).read_text().splitlines():
        sha, name = row.split()
        require(name, digest(root / name), sha)
        result.append(root / name)
    return result


src, headers, sdk, providers, io, ut, quartz, out = map(lambda p: Path(p).resolve(), sys.argv[1:])
prepare(src, out)
onyx = providers / "Onyx2D"
require("native CPU backend", digest(onyx), "4cb8146e55256e2ed26c5bf32defba706a5119983a9c8acb74931268c4ff3068")
common = [sdk / k[1:] for k in (FD, CF, OBJC, SYSTEM)]
cg = providers / "CoreGraphics"
base = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "11", "11",
        "-fixup_chains", "-no_uuid", "-adhoc_codesign", "-syslibroot", sdk, "-Z",
        "-undefined", "error", "--error-limit=0"]
before, after = {}, {}


def link(key, versions, objects, deps, api=None):
    name = Path(key).name
    for table, label in [(before, "old"), (after, "new")]:
        dst = out / (name + "." + label)
        args = list(objects)
        if table is after:
            if key == QC:
                args.append(out / "FilterKey.m.o")
            if key == IO:
                for file in ("CGImageSource.m.o", "CGImageDestination.m.o"):
                    args[args.index(io / file)] = out / file
        if api is not None:
            path = out / (dst.name + ".api")
            names = api | (extra[key] if table is after else set())
            path.write_text("".join(n + "\n" for n in sorted(names)))
            args.extend(["-dead_strip", "-exported_symbols_list", path])
        sp.run([*base, "-dylib", "-compatibility_version", versions[0], "-current_version", versions[1],
                "-install_name", key, *args, *deps, "-o", dst], check=True)
        if api is not None:
            require(name, exports(dst), names)
        table[key] = dst
        print(dst.name, len(exports(dst)), digest(dst), flush=True)
    old, new = before[key].read_bytes(), after[key].read_bytes()
    require(name, exports(before[key]) & extra[key], set())
    require(name, exports(after[key]), exports(before[key]) | extra[key])
    require(name, probe.macho.read(new)["dylibs"], probe.macho.read(old)["dylibs"])
    binds = set(probe.chained(new))
    require(name, set(probe.chained(old)) - binds, set())
    require(name, {k for k, o, _ in binds if o <= 0 or k == "__elfcalls"}, set())


link(IO, ("1", "1"), units(io, "units.sha256"), [onyx, common[2], *common[:2], common[3]],
     NAMES | set((here / "io.txt").read_text().split()))
link(UT, ("1", "709"), units(ut, "ut.sha256"), [providers / "LaunchServices", *common],
     API | set((here / "ut.txt").read_text().split()))
require("io4", digest(before[IO]), "120454d067af35b8ebce0221cd981c56332cb3759f2d62d31ca9e249858599cf")
require("ut3", digest(before[UT]), "f3e6b515c92a3707d7257b7902352369a771ea006e1bbd77eb20558dde4551bb")
link(QC, ("1.2", "1.11"), ["@" + str(quartz)],
     [cg, providers / "CoreText", onyx, after[IO], *common, providers / "IOSurface"])
require("local host", "_OBJC_CLASS_$_CAContext" in exports(before[QC]), True)

for label, flags in [("client", []), ("registry", ["-DREGISTRY"])]:
    obj = out / (label + ".o")
    sp.run(["clang", "-target", "arm64-apple-macos11", "-isysroot", headers, "-fblocks",
            "-O2", *flags, "-c", here / "client.m", "-o", obj], check=True)
    for omitted in [set(extra), {IO}, {UT}, {QC}, set()]:
        libs = [before[k] if k in omitted else after[k] for k in extra]
        dst = out / label
        result = sp.run([*base, "-pagezero_size", "0x4000", obj, *libs, cg, *common,
                         "-o", dst], capture_output=True, text=True)
        if not omitted:
            if result.returncode:
                raise RuntimeError(result.stderr)
            data = dst.read_bytes()
            imports = {(k, o) for k, o, _ in probe.chained(data)}
            for ordinal, (key, names) in enumerate(extra.items(), 1):
                require(key, {(k, o) for k, o in imports if k in names}, {(n, ordinal) for n in names})
            print(label, digest(dst), "ordinals and omissions passed")
        else:
            require("omission", result.returncode, 1)
            missing = {line.split("undefined symbol: ")[1] for line in result.stderr.splitlines()
                       if "undefined symbol: " in line}
            require(result.stderr, missing, set.union(*(extra[k] for k in omitted)))
