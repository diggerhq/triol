"""Exercise the copying bridge with pinned Data and Linux Foundation.NSData."""
from pathlib import Path
import subprocess
import sys
import tempfile

from check import FEATURES, HERE, sources


def test(repo, out):
    # Importing Linux Foundation in the upstream sources would introduce
    # duplicate DataProtocol conformances. Keep that import in the client.
    lib = out / "libSwiftBytes.so"
    flags = [arg for feature in FEATURES for arg in ("-enable-experimental-feature", feature)]
    subprocess.run(["swiftc", "-module-name", "SwiftBytes", "-emit-module", "-emit-library",
                    "-emit-module-path", out / "SwiftBytes.swiftmodule", "-o", lib,
                    "-D", "DATA_LEGACY_ABI", "-D", "NO_CSHIMS", "-enable-library-evolution",
                    "-parse-as-library", *flags, HERE / "Platform.swift", *sources(repo, out)],
                   check=True)
    client = out / "bridge-client"
    subprocess.run(["swiftc", "-I", out, lib, HERE / "bridge/Bridge.swift",
                    HERE / "bridge/main.swift", "-o", client], check=True)
    subprocess.run([client], check=True)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        test(Path(sys.argv[1]), Path(tmp).resolve())
