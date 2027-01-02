"""Build the pinned CoreVideo display-link subset and a separate lifecycle client."""
import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.check import digest, measure, output, probe
from link.graphics import CG
from link.strict import CF, OBJC, SYSTEM

CV = "/System/Library/Frameworks/CoreVideo.framework/Versions/A/CoreVideo"
API = {"_CVDisplayLink" + s for s in (
    "CreateWithActiveCGDisplays", "IsRunning", "Release", "SetCurrentCGDisplay",
    "SetOutputCallback", "Start", "Stop")}
LD = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-fixup_chains", "-no_uuid", "-adhoc_codesign", "-Z", "-ignore_auto_link",
      "-undefined", "error", "--error-limit=0"]


def compile_objects(src, work, ghostty):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        probe.require_equal(name, output("git", "-C", src/name, "rev-parse", "HEAD"), [pin["rev"]])
    probe.require_equal("Ghostty slice", digest(ghostty),
                        "45580c2ba25c9c3d8ea5b900521af8364776b5c3f54c066137a6d10b440f3a80")
    arm = ghostty.read_bytes()
    probe.require_equal("ordinal 17", probe.macho.read(arm)["dylibs"][16]["name"], CV)
    probe.require_equal("CoreVideo demand", sorted((n, w) for n, i, w in probe.chained(arm) if i == 17),
                        sorted((n, False) for n in API))
    root = src/"darling/src/frameworks/CoreVideo"
    source = root/"src/CVDisplayLink.mm"
    probe.require_equal("display link", digest(source),
                        "606f9b291c091adbcc271e46d0ca586a258c0acd50e99c6aac5773e47dcf20d1")
    work.mkdir()
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    headers = measure.header_map(str(src), str(work), profile)
    headers_sdk = src/"darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    services = headers_sdk/"System/Library/Frameworks/CoreServices.framework/Frameworks"
    flags = ["-F", str(services), "-DDARLING", "-I" + str(root/"include"), f"-ffile-prefix-map={src}=/tirol-src",
             f"-ffile-prefix-map={work}=/tirol-work"]
    for path in (source, Path(__file__).with_name("display_link.m")):
        obj = work/(path.stem + ".o")
        cmd = measure.command(str(src), str(work), profile, None, "clang",
                              str(path), str(obj), flags + headers)
        subprocess.run(cmd + (["-std=c++17", "-fno-exceptions"] if path == source else []),
                       check=True)
    (work/"exports").write_text("".join(n + "\n" for n in sorted(API)))


def check(path, deps):
    data = path.read_bytes()
    image = probe.macho.read(data)
    probe.require_equal("architecture", image["subtype"], "arm64")
    probe.require_equal("dependencies", [(d["name"], d["kind"]) for d in image["dylibs"]],
                        [(d, "load") for d in deps])
    imports = probe.chained(data)
    if not imports or any(w or not 1 <= i <= len(deps) for _, i, w in imports):
        raise ValueError("missing chained imports, weak or special ordinal")
    print(path.name, digest(path), len(imports), "imports")
    return imports


def build(src, work, ghostty, sdk):
    compile_objects(src, work, ghostty)
    cv, client = work/"CoreVideo", work/"client"
    provider = LD + ["-dylib", "-install_name", CV, "-compatibility_version", "1.2",
                     "-current_version", "1.5", "-dead_strip", "-exported_symbols_list",
                     work/"exports", work/"CVDisplayLink.o"]
    undefined = set(output("llvm-nm", "-u", "-j", work/"display_link.o"))
    probe.require_equal("client display-link calls", {n for n in undefined if n.startswith("_CV")}, API)
    negative = subprocess.run(provider + ["-o", work/"without-providers"],
                              capture_output=True, text=True)
    missing = {line.split()[-1] for line in negative.stderr.splitlines() if "undefined symbol:" in line}
    required = {"_CGGetActiveDisplayList", "_CGDisplayCopyDisplayMode", "_CGDisplayModeRelease",
                "_CGDisplayModeGetRefreshRate", "_pthread_create", "__CFRuntimeCreateInstance"}
    if not negative.returncode or not required <= missing or "_CGOpenGLDisplayMaskToDisplayID" in missing:
        raise ValueError("unexpected provider-free link: " + negative.stderr)
    print("7 display-link calls compiled,", len(missing), "external symbols before linking")
    if sdk is None:
        return
    cg, cf, objc, system = [sdk/n.lstrip("/") for n in (CG, CF, OBJC, SYSTEM)]
    subprocess.run(provider + ["-syslibroot", sdk, cg, cf, objc, system, "-o", cv], check=True)
    check(cv, [CG, CF, OBJC, SYSTEM])
    probe.require_equal("install name", probe.macho.read(cv.read_bytes())["id"], CV)
    exports = {line.split()[1] for line in output("llvm-objdump", "--macho", "--exports-trie", cv)
               if line.startswith("0x")}
    probe.require_equal("direct exports", exports, API)
    # Match the signed C05 main image layout on both slides.
    subprocess.run(LD + ["-syslibroot", sdk, "-pagezero_size", "0x4000",
                         work/"display_link.o", cv, cg, system, "-o", client], check=True)
    imports = check(client, [CV, CG, SYSTEM])
    probe.require_equal("client imports", {n for n, i, _ in imports if i == 1}, API)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "work", "ghostty"):
        parser.add_argument(arg, type=lambda x: Path(x).resolve())
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--sdk", type=lambda x: Path(x).resolve())
    mode.add_argument("--compile-only", action="store_const", dest="sdk", const=None)
    build(**vars(parser.parse_args()))
