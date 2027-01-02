"""Relink full AppKit with a host-only CPU QuartzCore diagnostic."""
import argparse
from collections import Counter
from pathlib import Path
import re
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import AK, ENGINES, QUARTZ, exports, sources
from link.check import digest, measure, output, probe
from link.onyx import diagnostic, require

DROP = {"CAContext", "CALayerContext", "CALayerHost", "CAOpenGLLayer",
        "CARemoteLayer", "CARenderer", "CAWindowOpenGLContext"}
ANIM = {"__CALayerApplyAnimations", "__CALayerRedrawsForAnimations"}
GL = {"_OBJC_CLASS_$_CAOpenGLLayer", "_OBJC_METACLASS_$_CAOpenGLLayer"}
CORE = {"_OBJC_CLASS_$_" + n for n in ("CADisplayLink", "CALayer", "CALayerContext",
                                       "CATransaction")} | {"_OBJC_METACLASS_$_CALayer"}


def compile_cpu(src, metal, work):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", src/name, "rev-parse", "HEAD"), [pin["rev"]])
    require("Metal headers", output("git", "-C", metal, "rev-parse", "HEAD"),
            output("git", "-C", src/"darling", "rev-parse", "HEAD:src/external/metal"))
    root = src/"darling-cocotron/QuartzCore"
    renderer, layer = root/"CARenderer.m", root/"CAOpenGLLayer.m"
    require("renderer", digest(renderer),
            "c7f2a5afce4c2a1fc92d42499ac8e306ba8c5bc63979e2809d9b586fca6b8ad8")
    require("superclass", digest(layer),
            "4cb8f9e851033d30bcd251be9a5a61bed88388e7a58a8e98070aef69f2ec87ec")
    # Declarations, animation clock traversal and interpolation only.
    lines = renderer.read_text().splitlines(True)
    (work/"animation.inc").write_text("".join(lines[:50] + lines[577:644] + lines[671:1881]))
    (work/"superclass.inc").write_text("".join(layer.read_text().splitlines(True)[:55]))
    profile = measure.load("profile.json")
    headers = measure.header_map(str(src), str(work), profile)
    (work/"objc4-include").mkdir()
    (work/"objc4-include/objc").symlink_to(src/"objc4/runtime")
    source = Path(__file__).resolve().with_suffix(".m")
    flags = ["-DDARLING", f"-ffile-prefix-map={src}=/tirol-src",
             f"-ffile-prefix-map={work}=/tirol-work", f"-ffile-prefix-map={source.parent}=/tirol-link"]
    flags += ["-I" + str(p) for p in (work, root, root/"include", root/"private-include", metal/"include")]
    obj = work/"cpu_quartz.o"
    subprocess.run(measure.command(str(src), str(work), profile, None, "clang",
                                   str(source), str(obj), flags + headers), check=True)
    return obj, sorted(p.name + ".o" for p in sources(root) if p.stem not in DROP)


def check_animations(image):
    rows = (line.split() for line in output("llvm-nm", image))
    defined = {row[2] for row in rows if len(row) == 3 and row[1] in ("t", "T")}
    require("animation definitions", ANIM - defined, set())


def run(src, metal, combined, app, thin, work, forward=None):
    work.mkdir()
    obj, names = compile_cpu(src, metal, work)
    require("CPU units", len(names), 43)
    inputs = shlex.split((app/"AppKit.inputs").read_text())
    require("QuartzCore input", inputs.count(str(combined/"QuartzCore")), 1)
    engines = inputs[inputs.index(str(combined/"QuartzCore")) + 1:]
    imageio = engines[-1:] == [str(combined/"ImageIO")]
    require("engines", [digest(Path(p)) for p in engines[:3]], list(ENGINES.values()))
    require("dependency count", len(engines), 3 + imageio)
    objects = [combined/"obj/QuartzCore"/name for name in names]
    base = work/"control"
    base.mkdir()
    version = ("1.2", "1.11")
    _, old, missing = diagnostic(base, QUARTZ, objects, engines, version)
    require("control animations", {n for n, o, _ in missing if o == -2} & ANIM, ANIM)
    require("control gaps", (CORE | GL) - old, GL | {"_OBJC_CLASS_$_CALayerContext"})
    _, available, binds = diagnostic(work, QUARTZ, objects + [obj], engines, version)
    require("GPU or animation imports", {n for n, _, _ in binds if n in ANIM or
            re.match(r"^_+(?:CGL|gl[A-Z]|egl[A-Z]|MTL|vk[A-Z])", n)}, set())
    require("flat imports", digest(work/"QuartzCore.flat"),
            "38c2071621cb7e85aeb85690e2ccaf12b777159a42585041122705c67515c9c4" if imageio else
            "fb84fc6a782178c2216f3f5c3e0c28b203da848808ccc134ca9202f2aaabbc7e")
    check_animations(work/"QuartzCore")
    require("class gaps", (CORE | GL) - available, set())
    (work/"QuartzCore.inputs").write_text(shlex.join([*map(str, objects), str(obj), *engines]) + "\n")
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    arm = thin.read_bytes()
    require("ordinal 21", probe.macho.read(arm)["dylibs"][20]["name"], QUARTZ)
    demand = {n for n, o, w in probe.chained(arm) if o == 21 and not w}
    require("Ghostty demand", len(demand), 8)
    require("Ghostty gap", demand - available, {"_OBJC_CLASS_$_CAMetalLayer"})
    original = (app/"AppKit").read_bytes()
    inputs[inputs.index(str(combined/"QuartzCore"))] = str(work/"QuartzCore")
    info, direct, new = diagnostic(work, AK, inputs, [], ("45", "1499.11"))
    require("AppKit bytes", digest(work/"AppKit"), digest(app/"AppKit"))
    require("exports", direct, exports(app/"AppKit"))
    require("full count", len(direct), 5444)
    require("providers", info["dylibs"], probe.macho.read(original)["dylibs"])
    require("bindings", Counter(new), Counter(probe.chained(original)))
    ordinal = [d["name"] for d in info["dylibs"]].index(QUARTZ) + 1
    require("full demand", {n for n, o, w in new if o == ordinal and not w}, CORE | GL)
    (work/"AppKit.inputs").write_text(shlex.join(inputs) + "\n")
    if forward:
        require("forwarding variant", digest(forward),
                "3228f3f0394da16c33c923962f5ae825958b89eebfb10f3a52ab6ac05e826f94")
        flat = {n for n, o, w in probe.chained(forward.read_bytes()) if o == -2 and not w}
        require("forward demand", flat & exports(combined/"QuartzCore"), CORE)
        require("lost exports", len(direct - exports(forward)), 52)
    print("Host only. Full AppKit 7/7, Ghostty 7/8. Strict links failed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("src", "metal", "combined", "app", "thin", "work", "--forward"):
        parser.add_argument(name, type=lambda p: Path(p).resolve())
    run(**vars(parser.parse_args()))
