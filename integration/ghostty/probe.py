"""Observe two independent host preflight paths for the pinned Ghostty main."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "research/v2-targets/tools"))
sys.path.insert(0, str(ROOT / "runtime/plan/fixtures"))
import acquire
import gen
import inventory
import macho

PLAN = ROOT / "runtime/plan/target/debug/tplan"
START = ROOT / "runtime/start/target/debug/tstart"
MAIN = "/Applications/Ghostty.app/Contents/MacOS/ghostty"
PIN = json.loads((HERE / "baseline.json").read_text())


def run(*args):
    proc = subprocess.run(args, stdout=subprocess.PIPE, text=True, timeout=60)
    return {"exit": proc.returncode, "json": json.loads(proc.stdout)}


def require_equal(label, actual, expected):
    if actual != expected:
        raise ValueError(f"{label} changed: {actual!r} != {expected!r}")


def controls(tmp):
    # Exercise the same planner with a complete, generated chained-fixup pair.
    exe, lib = tmp / "main", tmp / "lib"
    exe.write_bytes(gen.exe(chained=True))
    lib.write_bytes(gen.lib(chained=True))
    args = [PLAN, "--aliases", "--main", MAIN, "--image", f"{MAIN}={exe}"]
    missing = run(*args)
    require_equal("missing library", (missing["exit"], missing["json"].get("reason")), (1, "missing_dylib"))
    result = run(*args, "--image", f"{gen.LIB}={lib}", "--slide", f"{gen.LIB}=0x200000000")
    require_equal("control", (result["exit"], result["json"]["status"]), (0, "ok"))


def chained(arm):
    # Count import table entries, not bind sites or undefined nlist records.
    buf = macho.Buf(arm)
    pos = 32
    imports = []
    for _ in range(buf.u32(16)):
        if buf.u32(pos) == macho.LC_DYLD_CHAINED_FIXUPS:
            imports = macho.chained_imports(buf, buf.u32(pos + 8), buf.u32(pos + 12))
        pos += buf.u32(pos + 4)
    return imports


def swift_inventory(arm):
    libraries = macho.read(arm)["dylibs"]
    rows = []
    for name, ordinal, weak in chained(arm):
        if ordinal <= 0:
            continue
        library = libraries[ordinal - 1]
        path = library["name"]
        if (name.startswith("_$s") or Path(path).name.startswith("libswift")
                or path.endswith("/AppIntents")):
            rows.append((ordinal, path, library["kind"], "weak" if weak else "required", name))
    return sorted(rows)


def linkage(arm, thin):
    buf = macho.Buf(arm)
    imports = chained(arm)
    output = subprocess.check_output(
        ["llvm-objdump", "--macho", "--exports-trie", thin], text=True, timeout=60)
    exports = [line for line in output.splitlines() if line.startswith("0x")]
    return {
        "header_flags": f"0x{buf.u32(24):08x}",
        "chained_imports": len(imports),
        "ordinal_minus_3": sum(ordinal == -3 for _, ordinal, _ in imports),
        "exports": len(exports),
        "weak_exports": sum("[weak_def]" in line for line in exports),
    }


def provider_probe(tmp, provider, args):
    # Snapshot once so both tools receive the bytes whose digest was checked.
    source, digest = provider
    data = Path(source).read_bytes()
    signature = hashlib.sha256(data).hexdigest()
    require_equal("local libc++ SHA-256", signature, digest)
    path = tmp / "libc++.1.dylib"
    path.write_bytes(data)
    images = [*args, "--image", f"/usr/lib/libc++.1.dylib={path}"]
    out = tmp / "darling"
    return {
        "plan": run(PLAN, *images),
        "start": run(START, "--verify-signatures", "--large-store", *images, "--out", out),
        "launch_files": sorted(p.name for p in out.glob("*")),
    }


def framework_probe(tmp, app, arm, args, provider):
    # The first direct dependency (libc++) can mask a broken @rpath lookup.
    # Isolate the second one using the real run paths and bundled framework.
    main = macho.read(arm)
    install = main["dylibs"][1]["name"]
    require_equal("Sparkle install name", install, "@rpath/Sparkle.framework/Versions/B/Sparkle")
    rel = "Contents/Frameworks/" + install.removeprefix("@rpath/")
    source = app / rel
    if not inventory.inside(app, source):
        sys.exit("Framework outside Ghostty.app")
    data = source.read_bytes()
    (_, _, off, size), _ = macho.pick_arm64(data)
    sparkle = data[off:off + size]
    require_equal("Sparkle digest", hashlib.sha256(sparkle).hexdigest(), PIN["sparkle_sha256"])
    require_equal("Sparkle ID", macho.read(sparkle)["id"], install)
    thin = tmp / "Sparkle"
    thin.write_bytes(sparkle)
    image = ["--image", f"/Applications/Ghostty.app/{rel}={thin}"]

    control = tmp / "rpath-control"
    paths = [gen.cstr_cmd(0x8000001c, [12], path) for path in main["rpaths"]]
    control.write_bytes(gen.exe(deps=[(gen.LC_LOAD_DYLIB, install)], extra_cmds=paths, chained=True))
    synthetic = ["--aliases", "--main", MAIN, "--image", f"{MAIN}={control}"]
    local = {} if provider is None else {"darling": provider_probe(tmp, provider, [*args, *image])}
    out = tmp / "large"
    return {
        **local,
        "large_start": run(START, "--verify-signatures", "--large-store", *args,
                           *image, "--out", out),
        "large_launch_files": sorted(p.name for p in out.glob("*")),
        "control_without_sparkle": run(PLAN, *synthetic),
        "control_with_sparkle": run(PLAN, *synthetic, *image),
    }


def pinned_main(tmp, download):
    corpus = json.loads(Path(acquire.CORPUS).read_text())
    entry = next(e for e in corpus["apps"] if e["id"] == "ghostty")
    require_equal("archive pin", entry["sha256"], PIN["archive_sha256"])
    cache = acquire.default_cache()
    acquire.check_cache(cache)
    archive = acquire.archive_path(cache, entry)
    if not download and not Path(archive).is_file():
        sys.exit("Ghostty missing from cache. Run check.sh --download once.")
    if download:
        archive = acquire.fetch(entry, cache)
    else:
        acquire.verify(entry, archive)
    unpack = tmp / "bundle"
    unpack.mkdir()
    inventory.extract(archive, unpack)
    app = Path(inventory.find_bundle(unpack, entry))
    binary = app / "Contents/MacOS/ghostty"
    if not inventory.inside(app, binary):
        sys.exit("Executable outside Ghostty.app")
    data = binary.read_bytes()
    (_, _, offset, size), _ = macho.pick_arm64(data)
    arm = data[offset:offset + size]
    require_equal("slice", [offset, len(arm), hashlib.sha256(arm).hexdigest()],
                  [PIN["offset"], PIN["size"], PIN["sha256"]])
    return app, arm


def probe(tmp, download, provider=None):
    app, arm = pinned_main(tmp, download)
    thin = tmp / "ghostty"
    thin.write_bytes(arm)
    args = ["--aliases", "--main", MAIN, "--image", f"{MAIN}={thin}"]
    out = tmp / "out"
    return {
        **framework_probe(tmp, app, arm, args, provider),
        "linkage": linkage(arm, thin),
        "survey": run(PLAN, "--survey", thin),
        "plan": run(PLAN, *args),
        "start": run(START, "--verify-signatures", *args, "--out", out),
        "launch_files": sorted(p.name for p in out.glob("*")),
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--download", action="store_true", help="fetch the pinned DMG if missing")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--swift-imports", action="store_true",
                      help="only print verified AppIntents and Swift chained imports as TSV")
    mode.add_argument("--darling-libcxx", nargs=2, metavar=("FILE", "SHA256"),
                      help="also check a locally built ARM64 Darling libc++")
    options = parser.parse_args()
    expected = PIN["observed"].copy()
    if options.darling_libcxx is not None:
        expected["darling"] = PIN["darling"]["observed"]
    with tempfile.TemporaryDirectory() as work:
        acquire.check_cache(work)
        if options.swift_imports:
            _, arm = pinned_main(Path(work), options.download)
            rows = swift_inventory(arm)
            table = "".join("\t".join(map(str, row)) + "\n" for row in rows)
            require_equal("Swift inventory", hashlib.sha256(table.encode()).hexdigest(),
                          PIN["swift_rows_sha256"])
            print("ordinal\tlibrary\tload_kind\timport\tname")
            sys.stdout.write(table)
            sys.exit(0)
        controls(Path(work))
        observed = probe(Path(work), options.download, options.darling_libcxx)
    print(json.dumps(observed, indent=2))
    require_equal("preflight", observed, expected)
    print("BLOCKED at host preflight (baseline reproduced). No guest execution.", file=sys.stderr)
