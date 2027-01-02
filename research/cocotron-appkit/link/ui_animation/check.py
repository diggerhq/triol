# SPDX-License-Identifier: Apache-2.0
"""Run the Linux client and check the isolated ARM64 animation image on the host."""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.appkit import exports
from link.check import digest, output, probe
from link.shortcuts.check import CORE, LIB
from link.strict import OBJC, SYSTEM

require = probe.require_equal
CONCURRENCY = "/usr/lib/swift/libswift_Concurrency.dylib"
MATH = "/usr/lib/system/libsystem_m.dylib"


def native(work):
    swift = ["swiftc", "-swift-version", "6", "-parse-as-library"]
    subprocess.run([*swift, "-enable-library-evolution", "-module-name", "SwiftUI",
                    "-emit-library", "-emit-module", HERE / "Animation.swift",
                    HERE.parent / "binding_state/BindingState.swift", "-o", "libSwiftUI.so"],
                   cwd=work, check=True)
    subprocess.run([*swift, "-I", work, "-L", work, "-lSwiftUI", "-Xlinker", "-rpath",
                    "-Xlinker", work, HERE / "Client.swift", "-o", "client"], cwd=work, check=True)
    subprocess.run([work / "client"], check=True)


def run(cache, runtime, sdk, thin, work):
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    arm = thin.read_bytes()
    dep = probe.macho.read(arm)["dylibs"][21]
    require("ordinal 22", (dep["name"], dep["kind"], dep["compat"]), (LIB, "load", "1.0.0"))
    strong = {n for n, o, w in probe.chained(arm) if o == 22 and not w}
    api = HERE / "imports.txt"
    names = set(api.read_text().splitlines())
    require("strong imports", (len(strong), len(names), len(names & strong)), (654, 7, 7))
    work.mkdir()
    native(work)

    res = runtime / "res"
    lib = runtime / "install/lib/swift"
    obj = work / "Animation.o"
    subprocess.run([cache / "tc/usr/bin/swiftc", "-frontend", "-swift-version", "6",
                    "-target", "arm64-apple-macosx27.0", "-sdk", runtime / "sysroot",
                    "-resource-dir", res, "-Xcc", f"-fmodule-map-file={res}/shims/module.modulemap",
                    "-disable-readonly-static-objects", "-module-cache-path", "cache",
                    "-disable-implicit-string-processing-module-import", "-parse-as-library",
                    "-enable-library-evolution", "-module-name", "SwiftUI", "-O", "-emit-object",
                    "-emit-loaded-module-trace-path", "trace.json", "-I", HERE,
                    HERE / "Animation.swift", "-o", obj.name], cwd=work, check=True,
                   env=dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs")))
    loaded = json.loads((work / "trace.json").read_text())["swiftmodules"]
    require("installed modules", {Path(p).resolve() for p in loaded},
            {(lib / f"{m}.swiftmodule/arm64-apple-macos.swiftmodule").resolve()
             for m in ("Swift", "_Concurrency")})

    ids = [CORE, CONCURRENCY, OBJC, SYSTEM]
    deps = [lib / Path(CORE).name, lib / Path(CONCURRENCY).name, sdk / OBJC[1:], sdk / SYSTEM[1:]]
    math = sdk / MATH[1:]
    for name, path in zip([*ids, MATH], [*deps, math]):
        meta = probe.macho.read(path.read_bytes())
        require(name, (meta["id"], meta["subtype"], meta["filetype"]), (name, "arm64", "dylib"))
        if (meta.get("signature") or {}).get("kind") not in ("adhoc", "linker-signed"):
            raise ValueError(f"expected signed provider {name}")
        if name == SYSTEM:
            require("math reexport", [d["kind"] for d in meta["dylibs"] if d["name"] == MATH],
                    ["reexport"])

    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
          "-syslibroot", sdk, "-Z", "-ignore_auto_link", "-no_uuid", "-fixup_chains",
          "-adhoc_codesign", "-undefined", "error", "--error-limit=0", "-dylib",
          "-install_name", LIB, "-compatibility_version", "1", "-current_version", "1",
          "-exported_symbols_list", api, obj]
    image = work / "SwiftUI"
    subprocess.run([*ld, *deps, "-o", image], check=True)
    data = image.read_bytes()
    info = probe.macho.read(data)
    require("image", (info["id"], info["subtype"], info["filetype"], info["fixups"],
                      info["signature"]["kind"]), (LIB, "arm64", "dylib", "chained", "linker-signed"))
    require("loads", [(d["name"], d["kind"]) for d in info["dylibs"]], [(n, "load") for n in ids])
    require("exact exports", exports(image), names)
    bindings = probe.chained(data)
    require("providers", Counter((o, w) for _, o, w in bindings),
            {(1, False): 12, (2, False): 5, (3, False): 2, (4, False): 3})
    rows = [s.split() for s in output("llvm-objdump", "--macho", "--dyld-info", image)
            if s.startswith("__")]
    require("fixup sites", Counter(r[4] for r in rows), {"rebase": 63, "bind": 31})
    require("bound names", {r[-1] for r in rows if r[4] == "bind"}, {n for n, _, _ in bindings})
    for i, provider in enumerate(deps, 1):
        needed = {n for n, o, _ in bindings if o == i}
        require(provider.name, needed - exports(math if i == 4 else provider), set())
        dest = work / ("without-" + provider.name)
        result = subprocess.run([*ld, *(p for p in deps if p != provider), "-o", dest],
                                capture_output=True, text=True)
        errors = [s for s in result.stderr.splitlines() if "error:" in s]
        if not result.returncode or dest.exists() or any("undefined symbol: " not in s for s in errors):
            raise ValueError(f"unexpected omission result for {provider}: {result.stderr}")
        require(dest.name, {s.split("undefined symbol: ")[1] for s in errors}, needed)
    (work / "bindings.json").write_text(json.dumps(bindings, indent=2) + "\n")
    (work / "inputs.json").write_text(json.dumps(
        {p.name: digest(p) for p in [thin, obj, *deps, math]}, indent=2) + "\n")
    print("PASS", digest(image), len(names), "exports,", len(bindings), "imports,",
          Counter(r[4] for r in rows))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "runtime", "sdk", "thin", "work"):
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    run(**vars(parser.parse_args()))
