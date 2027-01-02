#!/usr/bin/env python3
"""Generate one arm64 macOS link interface using LLVM's Mach-O reader."""
import argparse
from pathlib import Path
import re
import subprocess
import tempfile


def generate(image, output, provisional=None):
    if output.suffix != ".tbd" or output.resolve() == image.resolve():
        raise ValueError("choose a separate .tbd output")
    if provisional and not re.fullmatch(r"[0-9a-f]{40}", provisional):
        raise ValueError("expected a full provisional source commit")
    with tempfile.TemporaryDirectory(dir=output.parent) as work:
        candidate = Path(work, "interface.tbd")
        subprocess.run(["llvm-readtapi", "--stubify", "--filetype=tbd-v4",
                        image, "-o", candidate], check=True)
        lines = candidate.read_text().splitlines()
        if not any(re.fullmatch(r"targets:\s*\[\s*arm64-macos\s*\]", line)
                   for line in lines):
            raise ValueError("expected only arm64-macos")
        # Match L04 facts' encoding of this MIG identifier. Its middle
        # substring is also A11's binary magic marker. YAML decodes the
        # escape before LLVM compares or links the actual symbol name.
        mig = "_task_register_dyld_shared_cache" + "_image_info"
        quoted = '"' + mig.removesuffix("_image_info") + r'\u005fimage_info"'
        lines = [re.sub(r"(?<![\w.])" + mig + r"(?=,|\s*\])", lambda _: quoted, line)
                 for line in lines]
        if provisional:
            lines.insert(1, f"# PROVISIONAL from {provisional}")
        candidate.write_text("".join(line.rstrip() + "\n" for line in lines))
        subprocess.run(["llvm-readtapi", "--compare", candidate, image], check=True)
        candidate.replace(output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--provisional", metavar="COMMIT")
    args = parser.parse_args()
    generate(args.image, args.output, args.provisional)
