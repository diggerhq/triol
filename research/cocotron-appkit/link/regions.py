"""Host-only QuickDraw region dependencies of the ARM64 HIToolbox build."""
import argparse
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link import hitoolbox
from link.appkit import exports
from link.apple_events import CC
from link.check import digest, measure, output, probe
from link.onyx import CG, CT, diagnostic, require, verify

HEAP = set("""__RecordDisposeHandle __RecordDisposeMMHandle __RecordHandleBlockSize
__RecordNewHandle __RecordSetHandleSize __RecordSetMMHandleSize""".split())
QD = ("/System/Library/Frameworks/ApplicationServices.framework/Versions/A/Frameworks/"
      "QD.framework/Versions/A/QD")
REGIONS = set("""_DiffRgn _DisposeRgn _EmptyRgn _EqualRect _GetRegionBounds _NewRgn
_OffsetRect _OffsetRgn _RectRgn _SectRgn _SetEmptyRgn _UnionRgn""".split())


def check_regions(before, after):
    require("flat region calls", sorted(row for row in before if row[0] in REGIONS),
            sorted((name, -2, False) for name in REGIONS))
    require("only region calls change", sorted(after),
            sorted((n, 3 if n in REGIONS else o, weak) for n, o, weak in before))


def run(a):
    w = a.work
    w.mkdir()
    baseline = w/"baseline"
    hitoolbox.run(argparse.Namespace(**dict(vars(a), work=baseline)))
    profile = measure.load("profile.json")
    headers = measure.header_map(str(a.src), str(w), profile)
    profile["appkit"]["prefix"] = []
    dar = a.src/"darling"
    sub = "src/external/libcxx"
    require("libcxx", output("git", "-C", dar/sub, "rev-parse", "HEAD"),
            output("git", "-C", dar, "rev-parse", "HEAD:" + sub))
    root = dar/"src/frameworks"
    flags = ["-DDARLING", f"-ffile-prefix-map={a.src}=/tirol-src"]

    def provider(install, version, sources, symbols, deps, expected):
        name = Path(install).name
        units = []
        for source in sources:
            obj = w/(source.name + ".o")
            extra = []
            if source.suffix == ".cpp":
                extra = ["-isystem", str(dar/sub/"include"), "-std=c++14"]
            cmd = measure.command(str(a.src), str(w), profile, None, "clang",
                                  str(source), str(obj), flags + extra + headers)
            subprocess.run(cmd, check=True)
            units.append(obj)
        api = w/(name + ".api")
        api.write_text("\n".join(sorted(symbols)) + "\n")
        inputs = [*units, "-dead_strip", "-exported_symbols_list", api, *deps]
        info, direct, binds = diagnostic(w, install, inputs, [], ("1", version))
        require(name + " exports", direct, symbols)
        verify(info, binds, {n for n, _, _ in binds}, expected)
        (w/(name + ".inputs")).write_text(shlex.join(map(str, inputs)) + "\n")

    qd = root/"ApplicationServices/QD/src"
    cc = root/"CoreServices/src/CarbonCore"
    provider(CC, "945", [cc/"MacRecordHeap.c", cc/"MacMemory.cpp"], HEAP, [], [])
    provider(QD, "1", [qd/"QDRects.c", qd/"QDRegions.c"], REGIONS,
             [w/"CarbonCore"], [(CC, HEAP, 6)])
    previous = baseline/"HIToolbox"
    args = shlex.split(previous.with_suffix(".inputs").read_text()) + [w/"QD"]
    info, direct, binds = diagnostic(w, hitoolbox.HI, args, [], ("1", "994.6"))
    require("events", direct, exports(previous))
    before = list(probe.chained(previous.read_bytes()))
    check_regions(before, binds)
    verify(info, binds, {n for n, _, _ in before},
           [(CG, exports(Path(args[-3])), 103), (CT, exports(Path(args[-2])), 9),
            (QD, REGIONS, 12)])
    require("CarbonCore residual", digest(w/"CarbonCore.flat"),
            "14e24ddd4572f6b56bf7214316f5286276beeaf72e6082b4d1fb83996021eb13")
    require("HIToolbox residual", digest(w/"HIToolbox.flat"),
            "5a1c9f50d3e2173909a2f6370fdffbcf8455f0da47209bffe0ab09d77e1bcdd9")
    require("QD residual", digest(w/"QD.flat"),
            "22a78accc2d86fd1ae1d9c7a89ca31b4be91ba5a3d0f303c0647c3ab436ffc7a")
    (w/"HIToolbox.inputs").write_text(shlex.join(map(str, args)) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("src", "base", "engines", "relink", "thin", "work"):
        parser.add_argument(field, type=lambda p: Path(p).resolve())
    run(parser.parse_args())
