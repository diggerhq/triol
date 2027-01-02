"""Select the one-frame C05 backend in a scratch ARM64 AppKit diagnostic."""
import argparse
from collections import Counter
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link import nongl
from link.appkit import exports
from link.check import AK, HERE, digest, measure, object_name, output, probe
from link.onyx import CG, diagnostic, require


def select(text):
    old = "processDisplay = [[NSDisplay alloc] init];"
    require("singleton allocation", text.count(old), 1)
    return '#import "tirol_display.h"\n' + text.replace(old, old.replace("NSDisplay", "TirolDisplay"))


def guard_registration(text):
    # Messaging nil returns zero, which also means NSOrderedSame. A bare
    # executable may have no bundle path to convert into a registration URL.
    test = '    if ([[path pathExtension] caseInsensitiveCompare: @"app"] != NSOrderedSame)'
    require("application bundle check", text.count(test), 1)
    return text.replace(test, "    if (!path) return;\n" + test)


def build_application(src, work, profile, flags):
    source = src/"darling-cocotron/AppKit/NSApplication.m"
    # Strip GL pacing before inserting a line, since the non-GL edits use
    # pinned line numbers. Both constructors retain normal registration.
    cpu = work/"cpu"
    cpu.mkdir()
    stripped = nongl.source_text(source)
    for target, text in [(work, source.read_text()), (cpu, stripped)]:
        temp = target/source.name
        temp.write_text(guard_registration(text))
        obj = target/"constructor.o"
        cmd = measure.command(str(src), str(work), profile, None, "clang", str(temp),
                              str(obj), ["-DDARLING", *flags])
        subprocess.run(cmd, check=True)
    return work/"constructor.o"


def check_bindings(old, new, providers):
    ordinal = providers.index(CG) + 1
    expected = Counter(old)
    expected[("_OBJC_METACLASS_$_CGWindow", ordinal, False)] += 1
    require("added imports", Counter(new) - expected, Counter())
    require("missing imports", expected - Counter(new), Counter())


def run(src, app, work, cg_screen_id=False):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", src/name, "rev-parse", "HEAD"), [pin["rev"]])
    rel = "AppKit/NSDisplay.m"
    source = src/"darling-cocotron"/rel
    require("NSDisplay", digest(source),
            "837146c0150e881dc59ea4a82a701afd05a4e08b7aebd58e4971457768bbc3fe")
    work.mkdir()
    temp = work/source.name
    temp.write_text(select(source.read_text()))
    profile = measure.load("profile.json")
    flags = ["-iquote", str(source.parent), "-iquote", str(HERE/"link")]
    flags += [f"-ffile-prefix-map={work}=/tirol-work", f"-ffile-prefix-map={src}=/tirol-src",
              f"-ffile-prefix-map={HERE}=/tirol-appkit"]
    flags += measure.header_map(str(src), str(work), profile)
    application = build_application(src, work, profile, flags)
    display = work/object_name(rel)
    backend = work/"tirol_display.o"
    sender = work/"xrgb.o"
    for path, obj in [(temp, display), (Path(__file__).with_suffix(".m"), backend)]:
        cmd = measure.command(str(src), str(work), profile, str(HERE/"shim/tirol_appkit_shim.h"),
                              "clang", str(path), str(obj), flags)
        if obj == backend:
            cmd.append("-fvisibility=hidden")
            if cg_screen_id:
                cmd.append("-DTIROL_CG_SCREEN_ID")
        subprocess.run(cmd, check=True)
    require("backend main display import", "_CGMainDisplayID" in output("llvm-nm", "-ju", backend),
            cg_screen_id)
    selectors = output("llvm-objdump", "--macho", "--section=__TEXT,__objc_methname", backend)
    require("backend screen setter", any(row.endswith("setCgDirectDisplayID:") for row in selectors),
            cg_screen_id)
    subprocess.run(["clang", "-target", measure.TARGET, "-O2", "-ffreestanding",
                    "-fno-stack-protector", "-fvisibility=hidden", "-c",
                    HERE.parents[1]/"runtime/start/fixtures/xrgb.c", "-o", sender], check=True)
    klass = "_OBJC_CLASS_$_TirolDisplay"
    require("selected class", klass in output("llvm-nm", "-u", display), True)
    inputs = shlex.split((app/"AppKit.inputs").read_text())
    require("input flags", [p for p in inputs if not Path(p).is_absolute()],
            ["-reexport_library"] * 3)
    constructors = [i for i, path in enumerate(inputs) if Path(path).name == application.name]
    require("one original application", len(constructors), 1)
    inputs[constructors[0]] = str(application)
    indices = [i for i, path in enumerate(inputs) if Path(path).name == display.name]
    require("one original display", len(indices), 1)
    i = indices[0]
    inputs[i:i+1] = list(map(str, [display, backend, sender]))
    (work/"AppKit.inputs").write_text(shlex.join(inputs) + "\n")
    info, symbols, binds = diagnostic(work, AK, inputs, [], ("45", "1499.11"))
    require("unchanged exports", symbols, exports(app/"AppKit"))
    baseline = (app/"AppKit").read_bytes()
    require("providers", info["dylibs"], probe.macho.read(baseline)["dylibs"])
    check_bindings(probe.chained(baseline), binds, [d["name"] for d in info["dylibs"]])
    local = {row.split(" t ", 1)[1] for row in output("llvm-nm", work/"AppKit") if " t " in row}
    needed = {"-[TirolDisplay newWindowWithDelegate:]", "-[TirolWindow cgContext]",
              "-[TirolWindow isMiniaturized]",
              "-[TirolDisplay colorWithName:]", "-[TirolDisplay draggingManager]",
              "-[TirolDisplay orderedWindowNumbers]", "-[TirolDisplay _screensFromDisplays]",
              "-[TirolDisplay _mainScreenMaxY]", "-[TirolScreen visibleFrame]",
              "-[TirolWindow flushBuffer]", "_tirol_present_xrgb"}
    require("missing backend methods", needed - local, set())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cg-screen-id", action="store_true",
                        help="propagate the active CoreGraphics ID to the CPU screen")
    for arg in ("src", "app", "work"):
        parser.add_argument(arg, type=lambda path: Path(path).resolve())
    run(**vars(parser.parse_args()))
