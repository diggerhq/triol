# SPDX-License-Identifier: Apache-2.0
"""Build the CoreServices umbrella for the pinned Ghostty import."""
import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import exports
from link.check import digest, probe
from link.uttype import LS

CS = "/System/Library/Frameworks/CoreServices.framework/Versions/A/CoreServices"
SYMBOL = "_LSCopyDefaultApplicationURLForContentType"
LD = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-dylib", "-no_uuid", "-adhoc_codesign", "-fixup_chains"]


def build(arm, provider, tmp):
    check = probe.require_equal
    check("slice", digest(arm), probe.PIN["sha256"])
    data = arm.read_bytes()
    dep = probe.macho.read(data)["dylibs"][13]
    check("ordinal 14", (dep["name"], dep["kind"], dep["compat"]), (CS, "load", "1.0.0"))
    check("imports", [row for row in probe.chained(data) if row[1] == 14], [(SYMBOL, 14, False)])
    check("LaunchServices ID", probe.macho.read(provider.read_bytes())["id"], LS)
    check("LaunchServices direct export", SYMBOL in exports(provider), True)

    # Give the linker only the umbrella on its command line for the client.
    sdk = tmp / "sdk"
    leaf = sdk / LS.lstrip("/")
    leaf.parent.mkdir(parents=True)
    leaf.symlink_to(provider.resolve())
    obj = tmp / "ref.o"
    subprocess.run(["clang", "-target", "arm64-apple-macos14", "-x", "assembler",
                    "-c", "-", "-o", obj], input=f".data\n.quad {SYMBOL}\n", text=True, check=True)
    image = tmp / "CoreServices"
    client = tmp / "client.dylib"
    for reexport in (False, True):
        subprocess.run(LD + ["-install_name", CS, "-compatibility_version", "1",
                             "-current_version", "1", "-o", image] +
                       (["-reexport_library"] if reexport else []) + [provider], check=True)
        data = image.read_bytes()
        info = probe.macho.read(data)
        check("ID", info["id"], CS)
        check("signature", info["signature"]["kind"], "linker-signed")
        check("dependency", [(d["name"], d["kind"]) for d in info["dylibs"]],
              [(LS, "reexport" if reexport else "load")])
        check("umbrella binds", probe.chained(data), [])
        result = subprocess.run(LD + ["-syslibroot", sdk, "-o", client, obj, image],
                                capture_output=True, text=True)
        if not reexport:
            if not result.returncode or SYMBOL not in result.stderr or client.exists():
                raise ValueError(f"unexpected ordinary dependency result {result}")
            continue
        if result.returncode:
            raise ValueError(result.stderr)
        data = client.read_bytes()
        check("client libraries", [d["name"] for d in probe.macho.read(data)["dylibs"]], [CS])
        check("client bind", probe.chained(data), [(SYMBOL, 1, False)])
    return image.read_bytes()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("thin", type=Path)
    parser.add_argument("launch_services", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        blob = build(args.thin, args.launch_services, Path(temp))
        with args.output.open("xb") as out:
            out.write(blob)
    print("PASS CoreServices reexport and ordinary-dependency negative (link only)")
