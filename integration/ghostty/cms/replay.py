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
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        _, arm = probe.pinned_main(Path(tmp), args.download)
        path = Path(tmp) / "main.arm64"
        path.write_bytes(arm)
        subprocess.run(
            ["cargo", "test", "--locked", "--", "--include-ignored", "--nocapture"],
            cwd=HERE,
            env={**os.environ, "GHOSTTY_ARM64": str(path)},
            check=True,
        )


if __name__ == "__main__":
    main()
