"""Host-only static SVG probe for the five CoreSVG imports of AppKit."""
import argparse
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from link.appkit import BASE, exports
from link.check import AK, UI, appkit_sources, digest, measure, object_name, output, probe
from link.onyx import diagnostic, require, verify

SVG = "/System/Library/PrivateFrameworks/CoreSVG.framework/Versions/A/CoreSVG"
API = {"_CGContextDrawSVGDocument", "_CGSVGDocumentCreateFromData",
       "_CGSVGDocumentGetCanvasSize", "_CGSVGDocumentRetain", "_CGSVGDocumentRelease"}


def build(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    root = a.src/"darling/src/private-frameworks/CoreSVG"
    abi = a.src/"darling/src/startup/mldr/host-svg"
    headers = a.nano/"src"
    for path, sha in [
        (root/"CoreSVG.c", "5fcde23e71ac7849a17cc884a3180fc0f571225163f458eca6327fe53aef3c8b"),
        (root/"SVGRenderer.c", "4c9db1cfea86790feac1bb83a1404942317bace23423625ae0277e30f42908be"),
        (headers/"nanosvg.h", "e34fd5d084be106cea972d19ce5d27fd96d17ba89f8d06bdceee058420c8b2b0"),
        (headers/"nanosvgrast.h", "79a9c5f4db19debf9f3a648a1589e96d92854f245a5cb4f3d823f263785234d8"),
    ]:
        require(path.name, digest(path), sha)
    inc = ["-I" + str(d) for d in (headers, abi)]
    pixels = HERE/"svg_pixels.c"
    subprocess.run(["cc", *inc, pixels, HERE/"svg_test.c", "-lm", "-o", a.work/"pixels"], check=True)
    subprocess.run([a.work/"pixels"], check=True)

    # Drop optional queries outside the requested API and the ELF loader.
    doc = (root/"CoreSVG.c").read_text()
    doc = doc[:doc.index("bool CGSVGDocumentContains")] + doc[doc.index("void CGContextDrawSVGDocument"):]
    doc = "".join(line for line in doc.splitlines(True) if "contains_wide_gamut" not in line)
    doc = doc.replace("svg_renderer_create(", "darling_svg_create(")
    glue = (root/"SVGRenderer.c").read_text()
    glue = (glue[:glue.index("#include <elfcalls")] + "#include <stdlib.h>\n"
            + glue[glue.index("static void release_pixels"):])
    sizes = "    uint32_t stride = width * 4;\n    uint32_t length = stride * height;"
    require("allocation site", glue.count(sizes), 1)
    glue = glue.replace(sizes, "    uint32_t length = svg_pixel_bytes(width, height);\n"
                        "    if (!length) return NULL;\n    uint32_t stride = width * 4;")
    glue = '#include "svg_size.h"\n' + glue
    (a.work/"SVGRenderer.c").write_text(glue.replace("host.render(", "darling_svg_render("))
    (a.work/"CoreSVG.c").write_text(doc)
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    flags = [*inc, "-I" + str(HERE), "-I" + str(root), "-I" + str(root/"include"), "-DDARLING",
             f"-ffile-prefix-map={a.src}=/tirol-src", f"-ffile-prefix-map={a.nano}=/nano",
             f"-ffile-prefix-map={a.work}=/work"]
    flags += ["-Dsvg_renderer_" + n + "=darling_svg_" + n for n in ("destroy", "dimensions")]
    flags += measure.header_map(str(a.src), str(a.work), profile)
    objects = []
    for source in (pixels, a.work/"CoreSVG.c", a.work/"SVGRenderer.c"):
        obj = a.work/(source.name + ".o")
        cmd = measure.command(str(a.src), str(a.work), profile, None,
                              "clang", str(source), str(obj), flags)
        subprocess.run(cmd, check=True)
        objects.append(obj)
    return objects


def run(a):
    baseline = a.base/"AppKit"
    require("AppKit baseline", digest(baseline), BASE)
    a.work.mkdir()
    units = build(a)
    names = a.work/"api"
    names.write_text("\n".join(sorted(API)) + "\n")
    info, public, imports = diagnostic(a.work, SVG, units, ["-dead_strip", "-exported_symbols_list", names], ("1", "1"))
    require("CoreSVG exports", public, API)
    demand = {n for n, _, _ in imports}
    verify(info, imports, demand, [])
    require("CoreSVG runtime demand", digest(a.work/"CoreSVG.flat"),
            "12d40b2f68d8b01f3d3a623ddbd59c529ec9981a1973866e2d0cac89aec7e390")
    (a.work/"CoreSVG.inputs").write_text("\n".join(map(str, units)) + "\n")
    objects = [a.base/("constructor.o" if n == "AppKit/NSApplication.m" else object_name(n))
               for n in appkit_sources()]
    require("AppKit objects", len(objects), 414)
    ui = a.base/"UIFoundation"
    info, direct, binds = diagnostic(a.work, AK, objects, ["-reexport_library", ui, a.work/"CoreSVG"],
                                     ("45", "1499.11"))
    require("AppKit exports", direct, exports(baseline))
    requests = {n for n, _, _ in probe.chained(baseline.read_bytes())}
    require("CoreSVG calls", requests & public, API)
    verify(info, binds, requests, [(UI, exports(ui), 40), (SVG, public, 5)],
           weak_flat={"__LSOpenFileOnHost"}, reexports={UI})
    print("Host only. AppKit binds all five CoreSVG calls and retains 1,055 flat imports.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "base", "nano", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    run(parser.parse_args())
