"""Strict SDK replay of CPU QuartzCore. Supply all provider paths in link order."""
import argparse
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.metal_device import METAL
from link.cpu_quartz import QUARTZ, check_animations, compile_cpu, digest, exports, probe, require


def check_image(path, install=None, *, allow_metal_coalescing=False):
    data = path.read_bytes()
    info = probe.macho.read(data)
    require(path.name, (info["filetype"], info["subtype"]), ("dylib", "arm64"))
    if install:
        require("install name", info["id"], install)
    libraries = [d["name"] for d in info["dylibs"]]
    bindings = probe.chained(data)
    # ld64 emits BIND_SPECIAL_DYLIB_WEAK_LOOKUP for coalescible C++
    # definitions. Only the opt-in Metal input can use its own exports here.
    local = set()
    if allow_metal_coalescing and install is None and info["id"] == METAL:
        local = exports(path)
    resolved = []
    for name, ordinal, weak in bindings:
        if ordinal == -3 and not weak and name in local:
            resolved.append((name, METAL))
            continue
        if not 1 <= ordinal <= len(libraries) or (install and weak):
            raise ValueError(f"{path}: non-strict import {name} (ordinal {ordinal}, weak={weak})")
        resolved.append((name, libraries[ordinal-1]))
    return resolved


def link(work, sdk, objects, providers, *, allow_metal_coalescing=False):
    if not sdk.is_dir() or not providers:
        raise ValueError("expected SDK directory and explicit providers")
    for path in providers:
        if path.suffix != ".tbd":
            check_image(path, allow_metal_coalescing=allow_metal_coalescing)
    image = work/"QuartzCore.strict"
    args = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "11", "11",
            "-dylib", "-fixup_chains", "-no_uuid", "-adhoc_codesign", "-install_name", QUARTZ,
            "-compatibility_version", "1.2", "-current_version", "1.11",
            "-Z", "-syslibroot", sdk, "-ignore_auto_link", "-undefined", "error",
            "--error-limit=0", *objects, *providers, "-o", image]
    (work/"strict.command").write_text(shlex.join(map(str, args)) + "\n")
    result = subprocess.run(args, stderr=subprocess.PIPE, text=True)
    (work/"strict.errors").write_text(result.stderr)
    if result.returncode:
        sys.stderr.write(result.stderr)
        result.check_returncode()
    bindings = check_image(image, QUARTZ)
    if not bindings:
        raise ValueError("no chained provider bindings")
    (work/"strict.bindings").write_text("".join(f"{n}\t{p}\n" for n, p in sorted(bindings)))
    return image


def run(src, metal, combined, work, sdk, providers):
    work.mkdir()
    obj, names = compile_cpu(src, metal, work)
    require("CPU units", len(names), 43)
    objects = [combined/"obj/QuartzCore"/name for name in names]
    image = link(work, sdk, objects + [obj], providers)
    public = work/"strict.exports"
    public.write_text("\n".join(sorted(exports(image))) + "\n")
    require("CPU exports", digest(public),
            "8c25d9d452a1a77f836e92c77b766b98a48e0434fea6875eb727ded1cc1c35c7")
    check_animations(image)
    print(image, digest(image), "630 exports, strict direct bindings")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("src", "metal", "combined", "work", "sdk"):
        parser.add_argument(name, type=lambda p: Path(p).resolve())
    parser.add_argument("providers", nargs="+", type=lambda p: Path(p).resolve())
    run(**vars(parser.parse_args()))
