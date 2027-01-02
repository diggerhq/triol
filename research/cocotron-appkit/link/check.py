"""Rebuild a partial, non-runnable AppKit pair for export inspection only."""
import argparse
import concurrent.futures
import csv
import hashlib
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(HERE / "tools"))
import measure
sys.path.insert(0, str(HERE.parents[1] / "integration/ghostty"))
import probe

AK = "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit"
UI = "/System/Library/PrivateFrameworks/UIFoundation.framework/Versions/A/UIFoundation"
HOOK = "___NSInitializeProcess"
KEYS = {"_NSFontAttributeName", "_NSForegroundColorAttributeName"}
EXCLUDE = {"AppKitSwiftStubs.m", "NSPrivateClassPlaceholders.m", "NSPrivateStubClasses.m",
           "NSStubForwarding.m", "swift_overlay_placeholder.m"}
EXTRA = {"NSFont.m", "NSFontDescriptor.m", "NSFontFamily.m", "NSFontManager.m",
         "NSImage.m", "NSImageRep.m", "NSSVGDocumentImageRep.m"}


def output(*args):
    return subprocess.check_output(args, text=True).splitlines()


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def appkit_sources():
    with (HERE/"results/build-files.tsv").open() as f:
        next(f)
        files = {row["file"] for row in csv.DictReader(f, delimiter="\t")
                 if row["status"] == "ok" and Path(row["file"]).name not in EXCLUDE}
    files.update("AppKit/" + name for name in EXTRA)
    return sorted(files)


def object_name(rel):
    return hashlib.sha256(rel.encode()).hexdigest()[:16] + ".o"


def build(a):
    src, work = a.src, a.work
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        probe.require_equal(name, output("git", "-C", src/name, "rev-parse", "HEAD"), [pin["rev"]])
    work.mkdir()
    files = appkit_sources()
    profile = measure.load("profile.json")
    headers = measure.header_map(str(src), str(work), profile)
    # Create the shared include link before parallel compiler jobs start.
    (work/"objc4-include").mkdir(exist_ok=True)
    (work/"objc4-include/objc").symlink_to(src/"objc4/runtime")
    includes = [f"-ffile-prefix-map={src}=/tirol-src",
                "-I", str(a.fontconfig), "-I", str(a.freetype),
                "-I", str(src/"darling/src/private-frameworks/CoreSVG/include")]

    def compile_one(rel):
        obj = work/object_name(rel)
        path = src/"darling-cocotron"/rel
        if rel == "NSTextAttributeKeys.m":
            path = src/"darling/src/private-frameworks/UIFoundation/src"/rel
        cmd = measure.command(str(src), str(work), profile, str(HERE/"shim/tirol_appkit_shim.h"),
                              "clang", str(path), str(obj), includes + headers)
        subprocess.run(cmd, check=True)
        return obj

    with concurrent.futures.ThreadPoolExecutor(a.jobs) as pool:
        objects = dict(zip(files, pool.map(compile_one, files)))
    probe.require_equal("NSApplication hook", HOOK in output("llvm-nm", "-ju",
                        objects["AppKit/NSApplication.m"]), True)
    # Use the Foundation constructor instead of a second explicit call.
    alt = work/"constructor.o"
    app = src/"darling-cocotron/AppKit/NSApplication.m"
    cmd = measure.command(str(src), str(work), profile, None, "clang", str(app), str(alt),
                          ["-DDARLING"] + includes + headers)
    subprocess.run(cmd, check=True)
    probe.require_equal("constructor variant", HOOK in output("llvm-nm", "-j", alt), False)
    objects["AppKit/NSApplication.m"] = alt
    keys = compile_one("NSTextAttributeKeys.m")
    common = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "11", "11",
              "-dylib", "-fixup_chains", "-no_uuid", "-adhoc_codesign"]
    for name, install, compat, version, inputs in [
            ("UIFoundation", UI, "1", "547.5", [keys]),
            ("AppKit", AK, "45", "1499.11", ["-reexport_library", work/"UIFoundation",
                                            *objects.values()])]:
        cmd = common + ["-install_name", install, "-compatibility_version", compat,
                        "-current_version", version, *inputs]
        with (work/(name + ".errors")).open("w") as log:
            strict = subprocess.run(cmd + ["-o", work/(name + ".strict")], stderr=log)
        if not strict.returncode or "undefined symbol:" not in (work/(name + ".errors")).read_text():
            raise ValueError("review strict link result for " + name)
        subprocess.run(cmd + ["-undefined", "dynamic_lookup", "-o", work/name], check=True)
    return len(objects)


def inspect(path, install):
    data = path.read_bytes()
    info = probe.macho.read(data)
    probe.require_equal("image", (info["id"], info["filetype"], info["subtype"]),
                        (install, "dylib", "arm64"))
    exports = {line.split()[1] for line in output("llvm-objdump", "--macho", "--exports-trie", path)
               if line.startswith("0x")}
    imports = probe.chained(data)
    flat = sorted(n for n, o, _ in imports if o == -2)
    if not flat:
        raise ValueError("expected unresolved diagnostic imports")
    (path.parent/(path.name + ".flat")).write_text("\n".join(flat) + "\n")
    print(path.name, digest(path), len(exports), "direct exports,", len(flat), "flat imports")
    return info, exports, imports


def verify(arm, work):
    probe.require_equal("Ghostty", hashlib.sha256(arm).hexdigest(), probe.PIN["sha256"])
    probe.require_equal("ordinal 8", probe.macho.read(arm)["dylibs"][7]["name"], AK)
    required = {n for n, o, w in probe.chained(arm) if o == 8 and not w}
    weak = {n for n, o, w in probe.chained(arm) if o == 8 and w}
    probe.require_equal("demand", (len(required), len(weak)), (86, 6))
    info, direct, imports = inspect(work/"AppKit", AK)
    _, keys, _ = inspect(work/"UIFoundation", UI)
    probe.require_equal("re-export", [(d["kind"], d["name"]) for d in info["dylibs"]],
                        [("reexport", UI)])
    probe.require_equal("direct gaps", required - direct, KEYS)
    probe.require_equal("key exports", required & keys, KEYS)
    probe.require_equal("key bindings", {n for n, o, w in imports if o == 1 and not w} & KEYS, KEYS)
    probe.require_equal("weak coverage", weak & (direct | keys), set())
    probe.require_equal("hook import", [r for r in imports if r[0] == HOOK], [])
    probe.require_equal("hook definition", HOOK in direct | keys, False)
    print("Ghostty AppKit names: 84 direct + 2 re-exported, 6 weak absent. Diagnostic only.")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for key in ("src", "work", "fontconfig", "freetype"):
        p.add_argument(key, type=lambda x: Path(x).resolve())
    p.add_argument("--jobs", type=int, default=4)
    p.add_argument("--thin", type=Path, help="local digest-checked Ghostty arm64 slice")
    a = p.parse_args()
    print(build(a), "AppKit objects")
    if a.thin:
        arm = a.thin.read_bytes()
    else:
        _, arm = probe.pinned_main(a.work, False)
    verify(arm, a.work)
