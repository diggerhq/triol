"""Measure AppKit without the host file chooser portal and system tray."""
import argparse
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link import check
from link.appkit import BASE, exports
from link.check import AK, HERE, appkit_sources, digest, measure, object_name, output, probe
from link.onyx import diagnostic, require

# Inclusive lines in pinned sources. Remove the private notifier attachment
# and its only call together. Leave the three built-in save panel paths.
CUTS = {
    "AppKit/NSSavePanel.subproj/NSOpenPanel.m": (
        "eb137626b199495eb1b47d04a87d280e17d9f781dff79ce56e1c1b35034b8057", [(204, 205)]),
    "AppKit/NSStatusBar.m": (
        "bfc49437fad03c36479918c460d7a30290329d88e438ec9eaeaaf9f3983cdac1", [(82, 82)]),
    "AppKit/NSStatusItem.m": (
        "7599336ebbe3f8d410432704744ed6f38cb902e40d51a014477d6cbfaddef644", [(99, 102)]),
    "AppKit/NSSavePanel.subproj/NSSavePanel.m": (
        "63e4828e9e2c64de0a3a3f6d65b045bdf741d2a8350a6fcaf34be16b605ddc24",
        [(624, 625), (687, 689), (740, 741)]),
}
REMOVED = {"_DarlingPortalBegin", "_DarlingPortalRunModal", "_OBJC_CLASS_$_NSStatusItemNotifier"}


def run(a):
    baseline = a.base/"AppKit"
    require("AppKit baseline", digest(baseline), BASE)
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    w = a.work
    w.mkdir()
    profile = measure.load("profile.json")
    headers = measure.header_map(str(a.src), str(w), profile)
    cuts = dict(CUTS)
    if a.local_reveal:
        # Keep viewer events and the enclosing-folder fallback. Omit only
        # the weak host reveal declaration, its call and related comments.
        cuts["AppKit/MacWorkspace.m"] = (
            "eacfbced4cc4ef55ca5a7d7c3739aeef75731f5cd490eac17120b12f7482994f",
            [(939, 940), (1005, 1006), (1011, 1012)])
    files = appkit_sources()
    require("changed units", set(files) & cuts.keys(), set(cuts))
    objects = []
    for rel in files:
        obj = "constructor.o" if rel == "AppKit/NSApplication.m" else object_name(rel)
        if rel not in cuts:
            objects.append(a.base/obj)
            continue
        path = a.src/"darling-cocotron"/rel
        sha, ranges = cuts[rel]
        require(rel, digest(path), sha)
        lines = path.read_bytes().splitlines(keepends=True)
        for start, end in ranges:
            lines[start-1:end] = [b"\n"] * (end-start+1)
        scratch = w/path.name
        require("no notifier attachment", b"_attachToStatusBar" in b"".join(lines), False)
        scratch.write_bytes(b"".join(lines))
        flags = ["-iquote", str(path.parent), f"-ffile-prefix-map={a.src}=/tirol-src",
                 f"-ffile-prefix-map={w}=/tirol-work"]
        cmd = measure.command(str(a.src), str(w), profile, str(HERE/"shim/tirol_appkit_shim.h"),
                              "clang", str(scratch), str(w/obj), flags + headers)
        subprocess.run(cmd, check=True)
        objects.append(w/obj)
    ui = w/"UIFoundation"
    ui.symlink_to(a.base/"UIFoundation")
    (w/"AppKit.inputs").write_text(shlex.join(map(str, objects)) + "\n")
    _, direct, binds = diagnostic(w, AK, objects, ["-reexport_library", ui], ("45", "1499.11"))
    require("exports", direct, exports(baseline))
    before = list(probe.chained(baseline.read_bytes()))
    removed = [(n, -2, False) for n in REMOVED]
    if a.local_reveal:
        removed.append(("__LSOpenFileOnHost", -2, True))
    require("only desktop imports removed", sorted(before), sorted(binds + removed))
    check.verify(a.thin.read_bytes(), w)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "base", "thin", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    parser.add_argument("--local-reveal", action="store_true",
                        help="also omit the optional host file manager call")
    run(parser.parse_args())
