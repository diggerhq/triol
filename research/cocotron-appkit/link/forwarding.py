"""Host-only AppKit experiment without the generic object-signature fallback."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link import check
from link.appkit import BASE, exports
from link.check import AK, UI, HERE, appkit_sources, digest, measure, object_name, output, probe
from link.onyx import diagnostic, require

OMIT = set("""NSAccessibilityCustomChooser NSAccessibilityRemoteUIElement
NSCandidateListTouchBarItem NSCollectionViewGridLayout NSMediaLibraryBrowserController
NSMovieView NSOpenGLLayer NSPageController NSPulseGestureRecognizer NSRuleEditorViewSliceRow
NSScrubber NSScrubberItemView NSSpaceTouchBarItem NSTokenAttachment NSTokenAttachmentCell
_NSRuleEditorViewSliceHolder NSIBHelpConnector""".split())
REMOVED = {"_NSStubLogUnimplementedOnce", "_NSStubSignatureForSelector",
           "_OBJC_CLASS_$_CAOpenGLLayer", "_OBJC_METACLASS_$_CAOpenGLLayer",
           "_OBJC_METACLASS_$_NSTextAttachment"}


def build(a):
    src, work = a.src, a.work
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", src/name, "rev-parse", "HEAD"), [pin["rev"]])
    profile = measure.load("profile.json")
    headers = measure.header_map(str(src), str(work), profile)
    (work/"objc4-include").mkdir()
    (work/"objc4-include/objc").symlink_to(src/"objc4/runtime")
    files = appkit_sources()
    omit = [n for n in files if Path(n).stem in OMIT]
    require("omissions", (len(files), len(omit)), (414, 17))
    (work/"omit.txt").write_text("\n".join(object_name(n) for n in omit) + "\n")

    def compile_one(rel):
        orig = src/"darling-cocotron"/rel
        obj = "constructor.o" if rel == "AppKit/NSApplication.m" else object_name(rel)
        lines = orig.read_bytes().splitlines(keepends=True)
        if not any(line.strip() == b"NS_STUB_FORWARDING" for line in lines):
            return a.base/obj
        # Preserve line numbers and resolve quoted includes beside the original.
        temp = work/orig.name
        temp.write_bytes(b"".join(b"\n" if line.strip() == b"NS_STUB_FORWARDING"
                                  else line for line in lines))
        args = ["-iquote", str(orig.parent), f"-ffile-prefix-map={src}=/tirol-src",
                f"-ffile-prefix-map={work}=/tirol-work"]
        cmd = measure.command(str(src), str(work), profile, str(HERE/"shim/tirol_appkit_shim.h"),
                              "clang", str(temp), str(work/obj), args + headers)
        subprocess.run(cmd, check=True)
        return work/obj

    with ThreadPoolExecutor(a.jobs) as pool:
        objects = list(pool.map(compile_one, [n for n in files if n not in omit]))
    require("recompiled", sum(p.parent == work for p in objects), 20)
    return objects


def run(a):
    baseline = a.base/"AppKit"
    require("AppKit baseline", digest(baseline), BASE)
    require("Ghostty", digest(a.thin), probe.PIN["sha256"])
    a.work.mkdir()
    objects = build(a)
    (a.work/"AppKit.inputs").write_text(shlex.join(map(str, objects)) + "\n")
    ui = a.work/"UIFoundation"
    ui.symlink_to(a.base/"UIFoundation")
    _, direct, binds = diagnostic(a.work, AK, objects, ["-reexport_library", ui], ("45", "1499.11"))
    old = probe.chained(baseline.read_bytes())
    require("removed imports", {n for n, _, _ in old} - {n for n, _, _ in binds}, REMOVED)
    require("remaining bindings", sorted(binds), sorted(b for b in old if b[0] not in REMOVED))
    require("exports", digest(a.work/"AppKit.exports"),
            "d51f436c4e324be2aad810a411a572cf243ea1e6e3cfcd768b8880cd73ee6630")
    require("removed exports", (direct - exports(baseline), len(exports(baseline) - direct)), (set(), 52))
    check.verify(a.thin.read_bytes(), a.work)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "base", "thin", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    parser.add_argument("--jobs", type=int, default=4)
    run(parser.parse_args())
