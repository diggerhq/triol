# SPDX-License-Identifier: Apache-2.0
"""Replay the pinned CMS tests with the existing Ghostty acquisition checks."""
import argparse
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import probe


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--download", action="store_true", help="allow fetching the pinned DMG")
    parser.add_argument("--root-crl", type=Path, help="inspect a local DER CRL after tests")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        _, arm = probe.pinned_main(Path(tmp), args.download)
        path = Path(tmp) / "main.arm64"
        path.write_bytes(arm)
        env = {**os.environ, "GHOSTTY_ARM64": str(path)}
        if args.root_crl is not None:
            env["CARGO_NET_OFFLINE"] = "true"
        subprocess.run(
            ["cargo", "test", "--locked", "--", "--include-ignored", "--nocapture"],
            cwd=HERE,
            env=env,
            check=True,
        )
        if args.root_crl is not None:
            # A root list alone can never establish leaf status. Propagate
            # the diagnostic's nonzero exit without substituting cached data.
            result = subprocess.run(
                ["cargo", "run", "--locked", "--offline", "--example", "root_crl",
                 "--", path, args.root_crl.resolve()],
                cwd=HERE,
            )
            sys.exit(result.returncode)


if __name__ == "__main__":
    main()
