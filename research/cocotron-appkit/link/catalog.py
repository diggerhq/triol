"""Host-only CoreUI import check for the AppKit baseline."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import BASE, exports
from link.check import AK, UI, appkit_sources, digest, measure, object_name, output, probe
from link.onyx import diagnostic, require, verify


LIB = "/usr/lib/libcompression.dylib"
CUI = "/System/Library/PrivateFrameworks/CoreUI.framework/Versions/A/CoreUI"
API = {"_OBJC_CLASS_$_CUI" + name for name in (
    "Catalog", "NamedImage", "NamedVectorPDFImage", "NamedVectorSVGImage")}
# The last methods here implement generic forwarding of unrecognized selectors.
TAILS = {
    "CUICatalog.m": ("5283ba9cca49cfc6315ab9b11a8629138d7dec85947e22553709ea33d183737f", 2),
    "CUINamedLookup.m": ("b174c9d93cd39d3ff6dab37084b17265a48cd055a451f8b08f54ddbd7737a41e", 1),
}


def without_forwarding(path, work):
    sha, count = TAILS[path.name]
    require(path.name, digest(path), sha)
    text = path.read_text()
    body, tail = text.split("- (NSMethodSignature *)methodSignatureForSelector:", 1)
    require("fallback pairs", (tail.count("DarlingStubMethodSignature"),
            tail.count("DarlingStubForwardInvocation")), (count, count))
    scratch = work/path.name
    scratch.write_text(body.replace("#import <darling-stub-forwarding.h>", "") + "@end\n")
    return scratch


def build(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    root = a.src/"darling/src/private-frameworks/CoreUI"
    names = ["CUI" + n + ".m" for n in (
        "CarStore", "Catalog", "NamedLookup", "NamedColor", "NamedData", "NamedImage",
        "NamedVectorImage", "NamedVectorPDFImage", "NamedVectorSVGImage", "NamedVectorGlyph")]
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    flags = [f"-ffile-prefix-map={a.src}=/tirol-src", "-DDARLING", "-I" + str(root/"include")]
    flags += ["-iquote", str(root/"src"), f"-ffile-prefix-map={a.work}=/tirol-work"]
    flags += measure.header_map(str(a.src), str(a.work), profile)
    (a.work/"objc4-include").mkdir()
    (a.work/"objc4-include/objc").symlink_to(a.src/"objc4/runtime")

    def compile_one(name):
        obj = a.work/(name + ".o")
        path = root/"src"/name
        if name in TAILS:
            path = without_forwarding(path, a.work)
        cmd = measure.command(str(a.src), str(a.work), profile, None,
                              "clang", str(path), str(obj), flags)
        subprocess.run(cmd, check=True)
        return obj

    with ThreadPoolExecutor(a.jobs) as pool:
        return list(pool.map(compile_one, names))


def decoder(a):
    repo = a.src/"darling/src/external/lzfse"
    require("LZFSE", output("git", "-C", repo, "rev-parse", "HEAD"),
            ["451f291743bb919cb1b78ced4110402fca52cf97"])
    root = repo/"src"
    sources = [Path(__file__).with_name("catalog_decode.c"), root/"lzfse_decode.c",
               root/"lzfse_decode_base.c", root/"lzfse_fse.c", root/"lzvn_decode_base.c"]
    test = a.work/"roundtrip"
    subprocess.run(["cc", "-O2", "-I", root, "-DCATALOG_HOST_TEST", *sources,
                    root/"lzfse_encode.c", root/"lzfse_encode_base.c", root/"lzvn_encode_base.c",
                    "-o", test], check=True)
    subprocess.run([test], check=True)
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    objects = []
    for source in sources:
        obj = a.work/(source.name + ".o")
        flags = ["-I", str(root), f"-ffile-prefix-map={a.src}=/tirol-src",
                 "-Wno-unknown-pragmas", "-Wno-unused-variable"]
        cmd = measure.command(str(a.src), str(a.work), profile, None, "clang",
                              str(source), str(obj), flags)
        subprocess.run(cmd, check=True)
        objects.append(obj)
    api = a.work/"compression.api"
    api.write_text("_compression_decode_buffer\n")
    flags = ["-dead_strip", "-exported_symbols_list", api]
    (a.work/"compression.inputs").write_text(shlex.join(map(str, objects + flags)) + "\n")
    info, public, binds = diagnostic(a.work, LIB, objects, flags, ("1", "1"))
    require("decoder API", public, {"_compression_decode_buffer"})
    require("decoder imports", digest(a.work/"libcompression.dylib.flat"),
            "f51f20a72908957630016671ab1e9e6ad8f1e6600bb091313a4916f5b2f7525e")
    verify(info, binds, set((a.work/"libcompression.dylib.flat").read_text().splitlines()), [])
    return public


def run(a):
    baseline = a.base/"AppKit"
    require("AppKit baseline", digest(baseline), BASE)
    a.work.mkdir()
    units = build(a)
    (a.work/"CoreUI.inputs").write_text(shlex.join(map(str, units)) + "\n")
    compression = decoder(a)
    info, public, imports = diagnostic(a.work, CUI, units, [a.work/"libcompression.dylib"], ("1", "608.3"))
    require("catalog imports", digest(a.work/"CoreUI.flat"),
            "790b36da55d14163926dc4d2c2601c9d00b29d52031e11e507a23a4acc70b194")
    require("catalog exports", digest(a.work/"CoreUI.exports"),
            "b5e4198b4ea02d609ca9677300d60eeabf62789a211236ed7285f4d9c0a51402")
    demand = set((a.work/"CoreUI.flat").read_text().splitlines())
    verify(info, imports, demand | compression, [(LIB, compression, 1)])
    image = a.work/"CoreUI"
    objects = [a.base/("constructor.o" if n == "AppKit/NSApplication.m" else object_name(n))
               for n in appkit_sources()]
    require("AppKit objects", len(objects), 414)
    ui = a.base/"UIFoundation"
    info, direct, binds = diagnostic(a.work, AK, objects, ["-reexport_library", ui, image],
                                     ("45", "1499.11"))
    require("AppKit exports", direct, exports(baseline))
    requests = {n for n, _, _ in probe.chained(baseline.read_bytes())}
    require("CoreUI imports", requests & public, API)
    verify(info, binds, requests, [(UI, exports(ui), 40), (CUI, public, 4)],
           weak_flat={"__LSOpenFileOnHost"}, reexports={UI})
    print("Host only. AppKit binds four CoreUI imports.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "base", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    parser.add_argument("--jobs", type=int, default=4)
    run(parser.parse_args())
