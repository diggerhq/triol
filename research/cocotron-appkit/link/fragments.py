"""Measure UIFoundation text layout without generic forwarding."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import sources
from link.check import UI, digest, measure, output
from link.onyx import diagnostic, require, verify


def run(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    a.work.mkdir()
    profile = measure.load("profile.json")
    flags = measure.header_map(str(a.src), str(a.work), profile)
    root = a.src/"darling/src/private-frameworks/UIFoundation"

    (a.work/"objc4-include").mkdir()
    (a.work/"objc4-include/objc").symlink_to(a.src/"objc4/runtime")

    def compile_one(path):
        obj = a.work/(path.name + ".o")
        args = ["-DDARLING", "-iquote", str(root/"src"), f"-ffile-prefix-map={a.src}=/tirol-src"]
        args += ["-I" + str(d) for d in (root, root/"include", root/"private-include")]
        cmd = measure.command(str(a.src), str(a.work), profile, None, "clang",
                              str(path), str(obj), args + flags)
        subprocess.run(cmd, check=True)
        return obj

    paths = sorted(sources(root))
    require("UIFoundation baseline units", len(paths), 48)
    # Inclusive ranges remove the forwarding import and catch-all methods.
    cuts = {
        "NSATSTypesetter.m": ("97e91c369da216238809cd84b314f33e374cbf40f1dcdd1ee43dd815eabc483c",
                              [(81, 90)]),
        "NSTextLayoutFragment.m": ("c29f77b3dc228d2142037c293ad9777e0ef2fdb306720dbfd1243535e6dfc994",
                                   [(34, 34), (653, 673)]),
        "NSTextLineFragment.m": ("d0be367340bd1556eeb0df84a9ec75ff48d72d0b5957c2492ca8a39e555ff5f3",
                                 [(23, 23), (359, 378)]),
    }
    for name, (sha, ranges) in cuts.items():
        source = root/"src"/name
        require(name, digest(source), sha)
        lines = source.read_bytes().splitlines(keepends=True)
        for low, high in ranges:
            lines[low-1:high] = [b"\n"] * (high-low+1)
        temp = a.work/name
        temp.write_bytes(b"".join(lines))
        paths.append(temp)
    with ThreadPoolExecutor(a.jobs) as pool:
        units = list(pool.map(compile_one, paths))
    base = a.work/"baseline"
    base.mkdir()
    _, previous, old = diagnostic(base, UI, units[:48], [], ("1", "547.5"))
    for obj in units[48:]:
        selectors = set(obj.read_bytes().split(b"\0"))
        require("no catch-all selectors", selectors & {b"forwardInvocation:", b"methodSignatureForSelector:"}, set())
        method = b"sharedSystemTypesetter" if obj.name == "NSATSTypesetter.m.o" else b"drawAtPoint:inContext:"
        require(obj.name, method in selectors, True)
    (a.work/"UIFoundation.inputs").write_text(shlex.join(map(str, units)) + "\n")
    info, public, imports = diagnostic(a.work, UI, units, [], ("1", "547.5"))
    classes = {"_OBJC_CLASS_$_" + Path(name).stem for name in cuts}
    before = {n for n, _, _ in old}
    after = {n for n, _, _ in imports}
    require("resolved classes", before - after, classes)
    require("new exports", (previous - public, len(public - previous), classes <= public),
            (set(), 38, True))
    require("new dependencies", len(after - before), 19)
    require("UIFoundation imports", digest(a.work/"UIFoundation.flat"),
            "537cd7769eb4f88ec0aa036acaf3e522d92ebae0f7085b30967a5fe6ea096847")
    require("UIFoundation exports", digest(a.work/"UIFoundation.exports"),
            "0fc3b0d009c098bd6a07af00f0baf46ecac13f59b0288a2f09212d149c751c00")
    verify(info, imports, after, [])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    parser.add_argument("--jobs", type=int, default=4)
    run(parser.parse_args())
