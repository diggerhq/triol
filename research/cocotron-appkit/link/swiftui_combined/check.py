# SPDX-License-Identifier: Apache-2.0
"""Link the SwiftUI value components together and test the final export offsets."""
import argparse
import hashlib
import importlib.util
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
LINK = HERE.parent.relative_to(ROOT)
sys.path.insert(0, str(HERE.parents[1]))
from link.check import digest, output, probe

require = probe.require_equal


def component(root, name):
    # While the component PRs are separate, allow local worktrees as inputs.
    path = root.resolve()/LINK/name/"check.py"
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def verify(path, expected, shortcuts):
    data = path.read_bytes()
    info = probe.macho.read(data)
    require("SwiftUI", (info["id"], info["subtype"], info["filetype"]),
            (shortcuts.LIB, "arm64", "dylib"))
    require("dependencies", [(d["name"], d["kind"]) for d in info["dylibs"]],
            [(shortcuts.CORE, "load")])
    require("core bindings", sorted(probe.chained(data)),
            sorted((name, 1, False) for name in shortcuts.BIND))
    exports = {row.split()[1]: int(row.split()[0], 16)
               for row in output("llvm-objdump", "--macho", "--exports-trie", path)
               if row.startswith("0x")}
    require("combined exports", sorted(exports), sorted(expected))
    return exports


def run(args):
    work = args.work.resolve()
    work.mkdir()
    arm = args.thin.read_bytes() if args.thin else probe.pinned_main(work, False)[1]
    require("Ghostty", hashlib.sha256(arm).hexdigest(), probe.PIN["sha256"])
    shortcuts = component(args.shortcuts_root, "shortcuts")
    layout = component(args.layout_root, "layout_values")
    dep = probe.macho.read(arm)["dylibs"][21]
    require("ordinal 22", (dep["name"], dep["kind"], dep["compat"]),
            (layout.LIB, "load", "1.0.0"))
    require("install name", shortcuts.LIB, layout.LIB)
    strong = {n for n, ordinal, weak in probe.chained(arm) if ordinal == 22 and not weak}

    # Select each family's public surface independently from the pinned client.
    families = {
        "shortcuts": ((shortcuts.KEY, shortcuts.MOD, shortcuts.SHORT), 32),
        "layout": (layout.FAMILIES, 24),
    }
    groups = {}
    for label, (prefixes, count) in families.items():
        groups[label] = {n for n in strong if n.startswith(prefixes)}
        require(label, len(groups[label]), count)
    expected = set.union(*groups.values())
    require("disjoint families", len(expected), sum(len(group) for group in groups.values()))
    (work/"exports").write_text("\n".join(sorted(expected)) + "\n")

    (work/"keys").mkdir()
    shortcuts.build(arm, work/"keys")
    subprocess.run(["clang", "-target", "arm64-apple-macos14", "-c", layout.HERE/"Values.S",
                    "-o", "Values.o"], cwd=work, check=True)
    objects = {
        "shortcuts": ["keys/Shortcuts.o", "keys/Constants.o"],
        "layout": ["Values.o"],
    }
    link = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
            "-Z", "-ignore_auto_link", "-fixup_chains", "-no_uuid", "-adhoc_codesign",
            "-dylib", "-install_name", layout.LIB, "-compatibility_version", "1",
            "-current_version", "1", "-exported_symbols_list", "exports",
            shortcuts.HERE/"Core.tbd"]
    for omitted, names in groups.items():
        partial = [obj for label, files in objects.items() if label != omitted for obj in files]
        result = subprocess.run(link + partial + ["-o", "incomplete"], cwd=work,
                                stderr=subprocess.PIPE, text=True)
        if not result.returncode or not any("undefined symbol: " + n in result.stderr for n in names):
            raise ValueError(f"missing {omitted} did not fail on its required symbols")
    inputs = [obj for files in objects.values() for obj in files]
    subprocess.run(link + inputs + ["-o", "SwiftUI"], cwd=work, check=True)
    path = work/"SwiftUI"
    offsets = verify(path, expected, shortcuts)
    print("PASS", digest(path), len(expected), "required exports,", len(strong - expected),
          "other strong SwiftUI imports remain", flush=True)
    if args.arm64:
        # Both callers must use offsets from the final image, not standalone builds.
        layout.execute(work, {n: offsets[n] for n in groups["layout"]})
        shortcuts.record(work, path.read_bytes(), {n: offsets[n] for n in groups["shortcuts"]})
        print("PASS both ARM64 callers and both negative controls on the combined image")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path)
    parser.add_argument("--thin", type=Path)
    parser.add_argument("--shortcuts-root", type=Path, default=ROOT)
    parser.add_argument("--layout-root", type=Path, default=ROOT)
    parser.add_argument("--arm64", action="store_true")
    run(parser.parse_args())
