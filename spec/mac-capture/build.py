#!/usr/bin/env python3
"""Build a fresh session. Never import an existing executable."""
import hashlib
import json
import platform
import subprocess
import sys
from pathlib import Path

ROOTS = "L01 L06 K03 K11 K14 R01 K06 K04".split()
HERE = Path(__file__).resolve().parent


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def host():
    return dict(os=platform.system(), arch=platform.machine(),
                release=platform.release(), macos=platform.mac_ver()[0])


def build(session):
    mac = sys.platform == "darwin"
    if not (sys.platform == "linux" or (mac and platform.machine() == "arm64")):
        raise SystemExit("requires Linux or native arm64 macOS")
    if session.is_relative_to(HERE.parent.parent):
        raise SystemExit("choose a session outside the checkout")
    session.mkdir(mode=0o700)
    cc = ["xcrun", "clang", "-arch", "arm64"] if mac else ["cc"]
    manifest = dict(v=0, host=host(), profile="mac" if mac else "linux-dry-run",
                    compiler=subprocess.check_output(cc + ["--version"], text=True),
                    python=platform.python_version(), probes={})
    for root in ROOTS:
        src = HERE / (root + (".m" if root == "R01" else ".c"))
        cmd = cc + ["-std=gnu11", "-Wall", "-pthread"]
        if not mac:
            cmd += ["-x", "c", "-Wextra", "-Werror"]
        cmd.append(str(src))
        if root == "K14":
            cmd.append("-lutil")
        if mac:
            if root == "K04":
                cmd.append("-fblocks")
            if root == "R01":
                cmd.append("-lobjc")
            if root == "K03":
                sdk = subprocess.check_output(["xcrun", "--show-sdk-path"], text=True).strip()
                defs = Path(sdk) / "usr/include/mach/mach_exc.defs"
                subprocess.run(["xcrun", "mig", "-arch", "arm64", "-isysroot", sdk,
                                "-user", "/dev/null", "-server", "server.c", str(defs)],
                               cwd=session, check=True)
                cmd.append("server.c")
        cmd += ["-o", root]
        subprocess.run(cmd, cwd=session, check=True)
        manifest["probes"][root] = dict(sha256=digest(session / root), build=cmd,
                                       source_sha256=digest(src))
    (session / "build.json").write_text(json.dumps(manifest, indent=2) + "\n")


if __name__ == "__main__":
    build(Path(sys.argv[1]).resolve())
