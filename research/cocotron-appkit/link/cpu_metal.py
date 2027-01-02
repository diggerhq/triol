"""Compile the shared-buffer CAMetalLayer against the pinned CPU QuartzCore headers."""
import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.cpu_quartz import compile_cpu, measure, output, require


def compile_layer(src, work):
    metal = src/"darling/src/external/metal"
    work.mkdir()
    cpu, names = compile_cpu(src, metal, work)
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    source = Path(__file__).resolve().with_suffix(".m")
    obj = work/"cpu_metal.o"
    flags = ["-DDARLING", "-DDARLING_METAL_ENABLED=1", "-I" + str(metal/"include"),
             f"-ffile-prefix-map={src}=/tirol-src", f"-ffile-prefix-map={source.parent}=/tirol-link"]
    headers = measure.header_map(str(src), str(work), profile)
    subprocess.run(measure.command(str(src), str(work), profile, None, "clang",
                                   str(source), str(obj), flags + headers), check=True)
    defined = set(output("llvm-nm", "-gjU", obj))
    for kind in ("CLASS", "METACLASS"):
        require(kind, "_OBJC_" + kind + "_$_CAMetalLayer" in defined, True)
    imports = set(output("llvm-nm", "-uj", obj))
    require("graphics forwarding", {n for n in imports if n.startswith(("_gl", "_CGL", "_egl", "__elfcalls"))}, set())
    require("Metal device", "_MTLCreateSystemDefaultDevice" in imports, True)
    return cpu, names, obj


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("src", "work"):
        parser.add_argument(name, type=lambda p: Path(p).resolve())
    parser.add_argument("--combined", type=Path)
    parser.add_argument("--sdk", type=Path)
    parser.add_argument("--providers", nargs="+", type=Path)
    args = parser.parse_args()
    strict = (args.combined, args.sdk, args.providers)
    if any(strict) and not all(strict):
        parser.error("strict mode requires --combined, --sdk and --providers together")
    cpu, names, obj = compile_layer(args.src, args.work)
    require("CPU units", len(names), 43)
    print("Compiled ARM64 CAMetalLayer and CPU context")
    if all(strict):
        from link.cpu_quartz_strict import link, check_animations, exports, digest
        baseline = args.work/"baseline"
        baseline.mkdir()
        objects = [args.combined/"obj/QuartzCore"/name for name in names] + [cpu]
        old = link(baseline, args.sdk, objects, args.providers, allow_metal_coalescing=True)
        public = baseline/"exports"
        public.write_text("\n".join(sorted(exports(old))) + "\n")
        require("CPU exports", digest(public),
                "8c25d9d452a1a77f836e92c77b766b98a48e0434fea6875eb727ded1cc1c35c7")
        image = link(args.work, args.sdk, objects + [obj], args.providers, allow_metal_coalescing=True)
        require("lost exports", exports(old) - exports(image), set())
        require("layer exports", {"_OBJC_" + k + "_$_CAMetalLayer" for k in ("CLASS", "METACLASS")}
                - exports(image), set())
        check_animations(image)
        print(image, digest(image), len(exports(image)), "exports")
