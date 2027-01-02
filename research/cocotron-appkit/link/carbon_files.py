"""Compare ARM64 CarbonCore file providers with the pinned resource and icon objects."""
import argparse
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link import apple_events as ae
from link.icons import FILE_API
from link.regions import HEAP
from link.onyx import diagnostic, require, verify, digest, output, measure

EXTRA = ("FileManagerHFS.cpp", "FileManagerVolumes.cpp", "DateTimeUtils.cpp")
API = HEAP | ae.CARBON | ae.RESOURCES | set(FILE_API) | {"_GetScriptManagerVariable"}


def run(a):
    dar = a.src/"darling"
    require("Darling", output("git", "-C", dar, "rev-parse", "HEAD"),
            [measure.load("pins.json")["darling"]["rev"]])
    dmg = "src/external/darling-dmg"
    require("darling-dmg", output("git", "-C", dar/dmg, "rev-parse", "HEAD"),
            output("git", "-C", dar, "rev-parse", "HEAD:" + dmg))
    a.work.mkdir()
    a.resources = True
    carbon, _ = ae.build(a, EXTRA)
    inputs = [a.icons/"MacMemory.cpp.o", a.icons/"MacRecordHeap.c.o", *carbon]
    api = a.work/"CarbonCore.api"
    api.write_text("\n".join(sorted(API)) + "\n")

    def link(path, objects):
        path.mkdir(exist_ok=True)
        info, direct, binds = diagnostic(path, ae.CC, objects,
                                        ["-dead_strip", "-exported_symbols_list", api], ("1", "945"))
        require("exports", direct, API)
        verify(info, binds, {n for n, _, _ in binds}, [])
        return {n for n, _, _ in binds}

    old = link(a.work/"base", inputs[:-len(EXTRA)])
    require("baseline imports", digest(a.work/"base/CarbonCore.flat"),
            "0ab147cf0a783de765cbd2fb94e57679b27854a59fcc574ca67a2b6d2271e0aa")
    new = link(a.work, inputs)
    require("file imports", digest(a.work/"CarbonCore.flat"),
            "2df8c358cec041ce19a3a23820f7525e02276c6c912a7830a3a229eb21ae1e11")
    require("changed imports", (len(old - new), len(new - old)), (16, 12))
    restored = set()
    for unit, count in zip(EXTRA, (7, 8, 1)):
        omitted = a.work/(unit + ".o")
        without = link(a.work/("without-" + unit), [obj for obj in inputs if obj != omitted])
        require("restored imports without " + unit, len(without & (old - new)), count)
        restored.update(without & (old - new))
    require("all internal helpers accounted for", restored, old - new)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("src", "icons", "work"):
        parser.add_argument(field, type=lambda p: Path(p).resolve())
    run(parser.parse_args())
