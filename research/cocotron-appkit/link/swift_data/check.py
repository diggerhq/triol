"""Build Swift Foundation's in-memory Data subset and check a Linux client."""
import argparse
import hashlib
from pathlib import Path
import runpy
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
REV = "3b2296d9ed86ccc4e653fe8190de568d75c94b47"
ARM = "45580c2ba25c9c3d8ea5b900521af8364776b5c3f54c066137a6d10b440f3a80"
ROOT = "Sources/FoundationEssentials/Data"
FILES = ["Data", "ContiguousBytes", "DataProtocol", "Collections+DataProtocol",
         "Pointers+DataProtocol", "Data+Iterator"]
FEATURES = ["BuiltinModule", "Lifetimes", "AddressableTypes", "AllowUnsafeAttribute",
            "AccessLevelOnImport", "VariadicGenerics"]


def sources(repo, out):
    git = ["git", "--no-replace-objects", "-C", repo]
    paths = [f"{ROOT}/{name}.swift" for name in FILES]
    paths.extend(subprocess.check_output(
        [*git, "ls-tree", "-r", "--name-only", REV, f"{ROOT}/Representations"],
        text=True).splitlines())
    for path in paths:
        target = out / Path(path).name
        target.write_bytes(subprocess.check_output([*git, "show", f"{REV}:{path}"]))
        yield target


def check(repo, arm, out):
    if hashlib.sha256(arm).hexdigest() != ARM:
        raise SystemExit("expected the pinned Ghostty ARM64 slice")
    chained = runpy.run_path(str(HERE.parents[3] / "integration/ghostty/probe.py"))["chained"]
    wanted = {name for name, ordinal, weak in chained(arm)
              if ordinal == 4 and not weak and name.startswith("_$s10Foundation4DataV")}
    lib = out / "libFoundation.so"
    flags = [arg for feature in FEATURES for arg in ("-enable-experimental-feature", feature)]
    inputs = list(sources(repo, out))
    def build(directory, options):
        subprocess.run(["swiftc", "-module-name", "Foundation", "-emit-module", "-emit-library",
                    "-emit-module-path", directory / "Foundation.swiftmodule", "-o", directory / lib.name,
                    *options, "-D", "NO_CSHIMS", "-enable-library-evolution",
                    "-parse-as-library", *flags, HERE / "Platform.swift", *inputs],
                   check=True)
    control = out / "control"
    control.mkdir()
    build(control, [])
    enum_metadata = "_$s10Foundation4DataV15_RepresentationON"
    default = subprocess.check_output(["nm", "-D", "--defined-only", "-j", control / lib.name],
                                      text=True).splitlines()
    if enum_metadata not in wanted or enum_metadata[1:] in default:
        raise SystemExit("default Linux storage did not distinguish the required enum")
    build(out, ["-D", "DATA_LEGACY_ABI"])
    client = out / "client"
    subprocess.run(["swiftc", HERE / "Client.swift", "-I", out, lib, "-o", client], check=True)
    loaded = subprocess.check_output(["ldd", client], text=True)
    providers = [line.strip().split()[0] for line in loaded.splitlines() if "libFoundation" in line]
    if providers != [str(lib)]:
        raise SystemExit(f"unexpected Foundation dependencies {providers}")
    subprocess.run([client], check=True)
    names = subprocess.check_output(["nm", "-D", "--defined-only", "-j", lib], text=True)
    missing = wanted - {"_" + name for name in names.splitlines()}
    for name in sorted(missing):
        print("missing", name)
    if len(wanted) != 14 or len(missing) != 5 or any(
            "So6NSDataC" not in name and "AA3URLV" not in name and "AcA3URLV" not in name
            for name in missing):
        raise SystemExit("unexpected Data coverage")
    print("Linux ELF names match 9/14 pinned Data imports")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("foundation", type=Path)
    parser.add_argument("thin", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        check(args.foundation, args.thin.read_bytes(), Path(tmp).resolve())
