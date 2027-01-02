# SPDX-License-Identifier: Apache-2.0
"""Strict host-only ARM64 SwiftUI value links against the installed L15 runtime."""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
LINK = HERE.parent
sys.path.insert(0, str(LINK.parent))
from link.appkit import exports
from link.check import digest, output, probe
from link.layout_values.check import FAMILIES
from link.shortcuts.check import KEY, MOD, SHORT, CORE, LIB
from link.strict import OBJC, SYSTEM

require = probe.require_equal
TARGET = "arm64-apple-macosx27.0"
VALUES = ("ColorScheme", "ControlSize", "DropOperation", "DropProposal", "TextAlignment",
          "MoveCommandDirection", "AccessibilityAdjustmentDirection", "RoundedCornerStyle",
          "CoordinateSpace", "BlendMode", "SubmitTriggers")
# SHA-256 of the sorted, newline-terminated names, independent of the object files.
LISTS = {70: "8764ef76bc15034939656fc53e402709089b7e963dc9e12ac1b016e863c3927b",
         101: "fb55f12171b69dd0fb8b7e58904ab3d0860bca02b1a09d2bd314ff4f0ccf5b05"}


def write_names(path, names):
    path.write_text("".join(name + "\n" for name in sorted(names)))


def compile_objects(cache, runtime, work, values):
    res = runtime / "res"
    lib = runtime / "install/lib/swift"
    env = dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs"))
    swift = [cache / "tc/usr/bin/swiftc", "-frontend", "-target", TARGET,
             "-sdk", runtime / "sysroot", "-resource-dir", res,
             "-Xcc", f"-fmodule-map-file={res}/shims/module.modulemap",
             "-disable-readonly-static-objects", "-module-cache-path", "cache",
             "-disable-implicit-string-processing-module-import", "-parse-as-library",
             "-enable-library-evolution", "-module-name", "SwiftUI", "-O", "-emit-object"]

    def build(source, name, builtin=False):
        obj = work / (name + ".o")
        trace = work / (name + ".json")
        flags = ["-parse-stdlib"] if builtin else ["-emit-loaded-module-trace-path", trace.name]
        subprocess.run([*swift, "-swift-version", "6", *flags, source, "-o", obj.name], cwd=work,
                       check=True, env=env)
        if not builtin:
            loaded = {Path(p).resolve() for p in json.loads(trace.read_text())["swiftmodules"]}
            expected = {(lib / f"{m}.swiftmodule/arm64-apple-macos.swiftmodule").resolve()
                        for m in ("Swift", "_Concurrency")}
            require(name + " installed modules", loaded, expected)
        return obj

    def assemble(source):
        obj = work / (source.stem + ".o")
        subprocess.run(["clang", "-target", TARGET, "-c", source, "-o", obj], check=True)
        return obj

    keys = LINK / "shortcuts"
    objects = {
        "shortcuts": [build(keys / "Shortcuts.swift", "Shortcuts", builtin=True),
                      assemble(keys / "Constants.S")],
        "layout": [assemble(LINK / "layout_values/Values.S")],
        "binding": [build(LINK / "binding_state/BindingState.swift", "BindingState")],
    }
    if values:
        objects["values"] = [build(values, "UIValues")]
    return objects


def inspect_image(path, expected, unfiltered=False):
    data = path.read_bytes()
    info = probe.macho.read(data)
    require("image", (info["id"], info["subtype"], info["filetype"], info["fixups"],
                      info["signature"]["kind"]), (LIB, "arm64", "dylib", "chained", "linker-signed"))
    require("loads", [(d["name"], d["kind"]) for d in info["dylibs"]],
            [(name, "load") for name in (CORE, OBJC, SYSTEM)])
    actual = exports(path)
    if not unfiltered:
        require("exact exports", actual, expected)
    bindings = probe.chained(data)
    for name, ordinal, weak in bindings:
        require(name, (ordinal, weak), ({"__objc_empty_cache": 2, "_free": 3}.get(name, 1), False))
    counts = Counter(o for _, o, _ in bindings)
    require("provider counts", counts, {1: 22 if len(expected) == 70 else 80, 2: 1, 3: 1})
    rows = [s.split() for s in output("llvm-objdump", "--macho", "--dyld-info", path)
            if s.startswith("__")]
    require("bind sites", Counter(r[-1] for r in rows if r[4] == "bind"),
            Counter(n for n, _, _ in bindings))
    fixups = Counter((r[0], r[4]) for r in rows)
    require("fixup sites", fixups, {("__DATA_CONST", "bind"): len(bindings),
            ("__DATA_CONST", "rebase"): 50 if len(expected) == 70 else 187, ("__DATA", "rebase"): 4})
    return actual, bindings


def omit(cmd, dest, expected):
    result = subprocess.run([*cmd, "-o", dest], capture_output=True, text=True)
    errors = [s for s in result.stderr.splitlines() if "error:" in s]
    if not result.returncode or dest.exists() or any("undefined symbol: " not in s for s in errors):
        raise ValueError(f"unexpected omission result for {dest.name}: {result.stderr}")
    require(dest.name, {s.split("undefined symbol: ")[1] for s in errors}, expected)


def run(cache, runtime, sdk, thin, work, values):
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    arm = thin.read_bytes()
    dep = probe.macho.read(arm)["dylibs"][21]
    require("ordinal 22", (dep["name"], dep["kind"], dep["compat"]), (LIB, "load", "1.0.0"))
    strong = {n for n, o, w in probe.chained(arm) if o == 22 and not w}
    weak = {n for n, o, w in probe.chained(arm) if o == 22 and w}
    require("demand", (len(strong), len(weak)), (654, 62))
    groups = {
        "shortcuts": {n for n in strong if n.startswith((KEY, MOD, SHORT))},
        "layout": {n for n in strong if n.startswith(FAMILIES)},
        "binding": set((LINK / "binding_state/imports.txt").read_text().splitlines()),
    }
    if values:
        prefixes = tuple(f"_$s7SwiftUI{len(t)}{t}" for t in VALUES)
        groups["values"] = {n for n in strong if n.startswith(prefixes)}
    expected = set.union(*groups.values())
    require("group sizes", list(map(len, groups.values())), [32, 24, 14] + ([31] if values else []))
    require("disjoint demand", len(expected & strong), sum(map(len, groups.values())))
    work.mkdir()
    api = work / "exports"
    write_names(api, expected)
    require("pinned names", digest(api), LISTS[len(expected)])
    deps = [runtime / "install/lib/swift/libswiftCore.dylib", sdk / OBJC[1:], sdk / SYSTEM[1:]]
    malloc = "/usr/lib/system/libsystem_malloc.dylib"
    allocator = sdk / malloc[1:]
    for name, path in zip((CORE, OBJC, SYSTEM, malloc), [*deps, allocator]):
        meta = probe.macho.read(path.read_bytes())
        require(name, (meta["id"], meta["filetype"], meta["subtype"]), (name, "dylib", "arm64"))
        if name == SYSTEM:
            require("malloc reexport", [d["kind"] for d in meta["dylibs"] if d["name"] == malloc],
                    ["reexport"])
        if (meta.get("signature") or {}).get("kind") not in ("adhoc", "linker-signed"):
            raise ValueError(f"expected signed provider {name}")

    objects = compile_objects(cache, runtime, work, values)
    inputs = [p for files in objects.values() for p in files]
    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
          "-syslibroot", sdk, "-Z", "-ignore_auto_link", "-fixup_chains", "-no_uuid",
          "-adhoc_codesign", "-undefined", "error", "--error-limit=0", "-dylib",
          "-install_name", LIB, "-compatibility_version", "1", "-current_version", "1"]
    raw = work / "unfiltered"
    subprocess.run([*ld, *inputs, *deps, "-o", raw], check=True)
    public, original = inspect_image(raw, expected, unfiltered=True)
    require("unfiltered coverage", public & (strong | weak), expected)
    write_names(work / "extra", public - expected)
    ld += ["-exported_symbols_list", api]
    image = work / "SwiftUI"
    subprocess.run([*ld, *inputs, *deps, "-o", image], check=True)
    _, bindings = inspect_image(image, expected)
    require("unchanged imports", Counter(bindings), Counter(original))
    for i, provider in enumerate([deps[0], deps[1], allocator], 1):
        needed = {n for n, ordinal, _ in bindings if ordinal == i}
        require(provider.name + " missing definitions", needed - exports(provider), set())
    for group, names in groups.items():
        omit([*ld, *(p for p in inputs if p not in objects[group]), *deps],
             work / ("without-" + group), names)
    for i, provider in enumerate(deps, 1):
        omit([*ld, *inputs, *(p for p in deps if p != provider)], work / ("without-" + provider.name),
             {n for n, ordinal, _ in bindings if ordinal == i})
    (work / "inputs.json").write_text(json.dumps(
        {p.name: digest(p) for p in [thin, *inputs, *deps, allocator]}, indent=2) + "\n")
    write_names(work / "remaining", strong - expected)
    write_names(work / "weak", weak)
    (work / "bindings").write_text("".join(f"{o}\t{n}\n" for n, o, _ in sorted(bindings)))
    print("PASS", digest(image), len(public), "unfiltered exports,", len(expected), "required,",
          len(bindings), "binds,", len(strong - expected), "strong names remaining")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "runtime", "sdk", "thin", "work"):
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    parser.add_argument("--values", type=lambda p: Path(p).resolve())
    run(**vars(parser.parse_args()))
