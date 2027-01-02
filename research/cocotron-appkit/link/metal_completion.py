"""Opt-in host build of enabled Metal with immediate CPU presentation."""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import shlex
import subprocess as sp
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.metal_device import METAL, VULKAN, digest, exports, measure, output, probe, require
from link.strict import FD, CF, OBJC, SYSTEM
from link.graphics import CG
from link.surface import INSTALL as SURFACE

HOOK = b"_tirolPresentAfterCompletion:"
INSERT = """
        if (tirolPresent(drawable, timing == MTLDrawablePresentationTiming::Immediate,
                [thisBuffer = _commandBuffer](auto notify) {
                    thisBuffer->addCompletedHandler([notify](std::shared_ptr<Indium::CommandBuffer> done) {
                        auto native = std::dynamic_pointer_cast<Indium::PrivateCommandBuffer>(done);
                        if (native) MTLIOSurfaceCopyCompleted(done);
                        notify(bool(native), native && native->error().has_value());
                    });
                })) return;
"""


def build(src, metal, vk, device, ind, sdk, thin, work):
    dar = src / "darling"
    root = metal / "deps/indium"
    version = output("llvm-config", "--version")[0]
    require("LLVM", version, "21.1.8")
    for repo, rev in [
        (vk, VULKAN),
        (metal, "2cf8e37c102acc60fa6038be4f097b6048dbbf64"),
        (root, "27ca5c6ce766a32d1ec32c130eda2654a2be89e5"),
        (dar, measure.load("pins.json")["darling"]["rev"]),
    ]:
        require(repo.name, output("git", "-C", repo, "rev-parse", "HEAD"), [rev])
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    source = metal / "src/Metal/MTLCommandBuffer.mm"
    require(
        "command buffer",
        digest(source),
        "f744cdcfd1641311a4b5a8bb4ea7dd1d1da379a38720b4722f38351e953f3ca6",
    )
    work.mkdir()
    profile = measure.load("profile.json")
    headers = measure.header_map(str(src), str(work), profile)
    cpp = dict(profile, appkit=dict(profile["appkit"], prefix=[]))
    common = ["-isystem", str(dar / "src/external/libcxx/include")]
    includes = [
        root / "include",
        root / "private-include",
        vk / "include",
        dar / "src/startup/mldr/elfcalls",
    ]
    paths = sorted(
        p
        for g in ["src/iridium/*.cpp", "private-include/iridium/*.hpp", "include/iridium/*.hpp"]
        for p in root.glob(g)
    )
    sp.run(
        [
            "cmake",
            "-DINPUTS=" + ";".join(map(str, paths)),
            "-DLLVM_VERSION=" + version,
            "-DFLAGS=arm64-apple-macos11 DARLING c++17 O0",
            "-DMACRO=INDIUM_TRANSLATOR_ID",
            "-DOUTPUT=" + str(work / "iridium-id.hpp"),
            "-P",
            root / "cmake/translator-id.cmake",
        ],
        check=True,
    )
    llvm = output("llvm-config", "--includedir")[0]

    def compile_unit(path):
        name = path.name
        guest = name in ("dynamic-vk.cpp", "dynamic-llvm.cpp")
        flags = ["-std=c++17", *common]
        if name == "dynamic-vk.cpp":
            old = path.read_text()
            require("Vulkan loader", old.count("libvulkan.so.1"), 5)
            path = work / name
            path.write_text(old.replace("libvulkan.so.1", "/usr/lib/libvulkan.1.dylib"))
        else:
            flags.append('-DHOST_LLVM_LIBNAME="/usr/lib/libLLVM-21.dylib"')
        if not guest:
            flags.insert(0, "-DDARLING")
        flags += ["-I" + str(p) for p in (includes[:3] if guest else includes + [work]) + [llvm]]
        obj = work / (name + ".o")
        cmd = measure.command(
            str(src), str(work), cpp, None, "clang", str(path), str(obj), flags + headers
        )
        if guest:
            cmd += ["-UDARLING", "-include", "dlfcn.h"]
        sp.run(cmd, check=True)
        return obj

    # Set up the objc symlink once before parallel compilation.
    vkobj = compile_unit(root / "src/indium/dynamic-vk.cpp")
    with ThreadPoolExecutor(4) as pool:
        iri = list(pool.map(compile_unit, [p for p in paths if p.suffix == ".cpp"]))

    def inputs(path):
        return [Path(x) for x in shlex.split(path.read_text()) if x.endswith(".o")]

    units = inputs(device / "Metal.inputs")
    core = inputs(ind / "libindium.dylib.inputs")
    kit = inputs(ind / "libindium_kit.dylib.inputs")
    require("object counts", list(map(len, [units, core, iri, kit])), [79, 49, 5, 1])
    units += [vkobj if p.name == vkobj.name else p for p in core] + iri + kit
    names = [p.name for p in units]
    require("guest loaders", (units.count(vkobj), names.count("dynamic-llvm.cpp.o")), (1, 1))
    providers = [
        FD,
        CF,
        OBJC,
        SYSTEM,
        "/usr/lib/libc++.1.dylib",
        "/System/Library/Frameworks/IOKit.framework/Versions/A/IOKit",
        SURFACE,
        CG,
    ]
    deps = [sdk / n[1:] for n in providers]
    for p, n in zip(deps, providers):
        info = probe.macho.read(p.read_bytes())
        require(p.name, (info["id"], bool(info["signature"])), (n, True))

    abi = sdk / "usr/lib/libc++abi.dylib"
    abi_info = probe.macho.read(abi.read_bytes())
    require("C++ ABI", (abi_info["id"], bool(abi_info["signature"])), ("/usr/lib/libc++abi.dylib", True))

    def link(dest):
        cmd = [
            "ld64.lld",
            "-arch",
            "arm64",
            "-platform_version",
            "macos",
            "11",
            "11",
            "-dylib",
            "-fixup_chains",
            "-no_uuid",
            "-adhoc_codesign",
            "-compatibility_version",
            "1",
            "-current_version",
            "1",
            "-syslibroot",
            sdk,
            "-Z",
            "-ignore_auto_link",
            "-undefined",
            "error",
            "--error-limit=0",
            "-install_name",
            METAL,
            *units,
            *deps,
            "-o",
            dest,
        ]
        dest.with_suffix(".command").write_text(shlex.join(map(str, cmd)) + "\n")
        sp.run(cmd, check=True)
        data = dest.read_bytes()
        image = probe.macho.read(data)
        binds = probe.chained(data)
        if not image["signature"] or any(
            o != -3 and not 1 <= o <= len(image["dylibs"]) for _, o, _ in binds
        ):
            raise ValueError("unsigned output or invalid binding")
        require("Metal install name", image["id"], METAL)
        require("C++ ABI load", image["dylibs"][5]["name"], abi_info["id"])
        require("weak imports", {n for n, _, weak in binds if weak}, set())
        public = exports(dest)
        external = {n for n, o, _ in binds if o == -3} - public
        require("nonlocal coalescing", len(external), 7)
        require("missing C++ operators", external - exports(abi), set())
        print(dest.name, digest(dest), len(public), len(binds), flush=True)
        return image["dylibs"], Counter(binds)

    base = work / "baseline"
    before = link(base)
    require(
        "stock enabled Metal",
        digest(base),
        "5469dcdbc1074d2de88d98e25454eac5421c4467ea27d71300528766013b51c1",
    )
    text = source.read_text()
    marker = "\t\tSEL selector = @selector(present);"
    require("ordinary fallback", text.count(marker), 1)
    modified = work / source.name
    modified.write_text(
        text.replace(
            "@interface NSObject (MTLTimedPresentationInternal)",
            '#include "metal_completion.hpp"\n@interface NSObject (MTLTimedPresentationInternal)',
        ).replace(marker, INSERT + marker)
    )
    flags = ["-DDARLING", "-DDARLING_METAL_ENABLED=1", "-std=gnu++17", *common]
    flags += [
        "-I" + str(p)
        for p in [
            Path(__file__).resolve().parent,
            source.parent,
            metal / "deps/mslc/include",
            metal / "include",
            metal / "private-include",
            *includes,
        ]
    ]
    for path, label in [(src, "src"), (metal, "metal"), (vk, "vulkan"), (work, "work")]:
        flags.append(f"-ffile-prefix-map={path}=/tirol-{label}")
    obj = work / (source.name + ".o")
    sp.run(
        measure.command(
            str(src), str(work), profile, None, "clang", str(modified), str(obj), flags + headers
        ),
        check=True,
    )
    require("one command buffer", names.count(obj.name), 1)
    units[names.index(obj.name)] = obj
    dest = work / "Metal"
    after = link(dest)
    require("dependencies", after[0], before[0])
    require("exports", exports(dest), exports(base))
    require("imports", after[1], before[1])
    require("selector", (HOOK in base.read_bytes(), HOOK in dest.read_bytes()), (False, True))
    demand = {n for n, o, w in probe.chained(thin.read_bytes()) if o == 19 and not w}
    require("Metal demand", len(demand), 7)
    require("missing imports", demand - exports(dest), set())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("src", "metal", "vk", "device", "ind", "sdk", "thin", "work"):
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    build(**vars(parser.parse_args()))
