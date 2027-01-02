"""Measure CoreGraphics without Linux write tracking or CGL pixel readback."""
import argparse
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.graphics import CG, verify
from link.onyx import diagnostic, digest, measure, probe, require

GL = {"_gl" + n for n in ("BindBuffer", "BufferData", "DeleteBuffers", "GetError",
                          "MapBuffer", "ReadPixels", "UnmapBuffer")}
DISPLAY = "CGDirectDisplay.m"


def rebuild(a):
    root = a.src/"darling-cocotron/CoreGraphics"
    source = root/DISPLAY
    require("display source", digest(source),
            "378955103d84958dfc76e34b05870857fa023a9800e749afbec01ba7b98efd17")
    # Use the existing null-provider path. Writes are unknown, forcing
    # full comparisons by both the damage reporter and the presenter.
    text = source.read_text()
    decl = "extern struct elf_calls *_elfcalls;"
    require("declaration", text.count(decl), 1)
    temp = a.work/DISPLAY
    temp.write_text(text.replace(decl, "static struct elf_calls *const _elfcalls = 0;"))
    profile = measure.load("profile.json")
    headers = measure.header_map(str(a.src), str(a.work), profile)
    (a.work/"objc4-include").mkdir()
    (a.work/"objc4-include/objc").symlink_to(a.src/"objc4/runtime")
    flags = ["-DDARLING", f"-ffile-prefix-map={a.src}=/tirol-src",
             f"-ffile-prefix-map={a.work}=/tirol-work", "-iquote", str(root)]
    flags += ["-I" + str(p) for p in (root, root/"include", a.cairo, a.fontconfig, a.freetype)]
    obj = a.work/(DISPLAY + ".o")
    cmd = measure.command(str(a.src), str(a.work), profile, None, "clang",
                          str(temp), str(obj), flags + headers)
    subprocess.run(cmd, check=True)
    return obj


def run(a):
    a.work.mkdir()
    base = a.work/"original"
    base.mkdir()
    units = sorted(a.graphics.rglob("*.o"))
    require("original objects", len(units), 79)
    version = ("64", "1070.22")
    _, public, before = diagnostic(base, CG, units, [], version)
    require("original", digest(base/"CoreGraphics"),
            "96b21bf55d180a0f5c365b7e90615e0de2e05d9e6423a3fb3457bc2e1defff1c")
    obj = rebuild(a)
    fallback = [obj if p.name == obj.name else p for p in units]
    control = a.work/"with-cgl"
    control.mkdir()
    _, full, tracked = diagnostic(control, CG, fallback, [], version)
    require("fallback exports", full, public)
    require("fallback imports", sorted(tracked), sorted(b for b in before if b[0] != "__elfcalls"))
    reduced = [p for p in fallback if p.name != "CGLPixelSurface.m.o"]
    require("CPU inputs", (len(reduced), reduced.count(obj)), (78, 1))
    _, exports, after = diagnostic(a.work, CG, reduced, [], version)
    require("CPU diagnostic", digest(a.work/"CoreGraphics"),
            "41adb2c99dc85b88f3bc55f4c186a5827c3b80443ef6b2823201ec90a71eef60")
    removed = GL | {"__elfcalls", "_OBJC_CLASS_$_O2Surface"}
    require("removed imports", {n for n, _, _ in before} - {n for n, _, _ in after}, removed)
    require("retained imports", sorted(after), sorted(b for b in before if b[0] not in removed))
    lost = public - exports
    require("CGL losses", (exports - public, len(lost), all("CGLPixelSurface" in n for n in lost)),
            (set(), 12, True))
    arm = a.thin.read_bytes()
    verify(arm, a.flat, exports)
    require("Ghostty overlap", lost & {n for n, _, _ in probe.chained(arm)}, set())
    (a.work/"CoreGraphics.inputs").write_text(shlex.join(map(str, reduced)) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("src", "graphics", "flat", "thin", "work", "cairo", "fontconfig", "freetype"):
        parser.add_argument(field, type=lambda p: Path(p).resolve())
    run(parser.parse_args())
