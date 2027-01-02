"""Check a host-only AppKit build with NSSound file playback disabled."""
import argparse
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link import check
from link.appkit import exports
from link.check import AK, HERE, digest, measure, object_name, output, probe
from link.onyx import diagnostic, require


def rebuild(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    rel = "AppKit/NSSound.m"
    source = a.src/"darling-cocotron"/rel
    require("NSSound", digest(source),
            "b85ed7c83cec43ad0e44dd8cec850b044c3e693d23694d5f9c1a15dc2d3d8a58")
    # Select the upstream unavailable-engine branch only within this translation
    # unit. Never change the target architecture or any SDK header conditions.
    lines = source.read_bytes().splitlines(keepends=True)
    for n in (51, 709, 733):
        lines[n-1] = b"#if 0\n"
    lines[123] = b"#if 1\n"
    temp = a.work/source.name
    temp.write_bytes(b"".join(lines))
    profile = measure.load("profile.json")
    args = ["-iquote", str(source.parent), f"-ffile-prefix-map={a.src}=/tirol-src",
            f"-ffile-prefix-map={a.work}=/tirol-work"]
    args += measure.header_map(str(a.src), str(a.work), profile)
    obj = a.work/object_name(rel)
    cmd = measure.command(str(a.src), str(a.work), profile, str(HERE/"shim/tirol_appkit_shim.h"),
                          "clang", str(temp), str(obj), args)
    subprocess.run(cmd, check=True)
    return obj


def run(a):
    parent = a.nongl/"AppKit"
    require("no GL variant", digest(parent),
            "339942f243e528cbfd10e97604749c27cb5aaf7e303411f887179f5aa812837c")
    arm = a.thin.read_bytes()
    require("Ghostty", digest(a.thin), probe.PIN["sha256"])
    a.work.mkdir()
    obj = rebuild(a)
    original = list(map(Path, shlex.split((a.nongl/"AppKit.inputs").read_text())))
    objects = [obj if p.name == obj.name else p for p in original]
    require("sound replacement", (len(objects), objects.count(obj)), (391, 1))
    (a.work/"AppKit.inputs").write_text(shlex.join(map(str, objects)) + "\n")
    ui = a.work/"UIFoundation"
    ui.symlink_to(a.nongl/"UIFoundation")
    _, direct, binds = diagnostic(a.work, AK, objects, ["-reexport_library", ui], ("45", "1499.11"))
    old = set(probe.chained(parent.read_bytes()))
    audio = {n for n, _, _ in old if n.startswith(("_AudioFile", "_ExtAudioFile", "_AudioQueue"))}
    require("audio references", len(audio), 22)
    removed = {(n, -2, False) for n in audio | {"_pthread_mutex_destroy"}}
    require("removed bindings", old - set(binds), removed)
    require("remaining bindings", sorted(binds), sorted(old - removed))
    require("Ghostty sound imports", {("_OBJC_CLASS_$_NSSound", 8, False),
            ("_$sSo7NSSoundC6AppKitE4beepyyFZ", 46, False)} - set(probe.chained(arm)), set())
    require("AppKit sound symbols", {"_OBJC_CLASS_$_NSSound", "_NSBeep"} - direct, set())
    require("all exports", direct, exports(parent))
    check.verify(arm, a.work)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "nongl", "thin", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    run(parser.parse_args())
