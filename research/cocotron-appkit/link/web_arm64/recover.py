# SPDX-License-Identifier: Apache-2.0
"""Recover WebKit input paths by content from trusted local build trees."""

import argparse
import hashlib
import json
import os
from pathlib import Path

LINK = Path(__file__).resolve().parents[1]
CORE = "/usr/lib/swift/libswiftCore.dylib"
DYLD = "/usr/lib/dyld"
PARENTS = {"Carbon", "CoreServices", "ApplicationServices", "Metal"}


def pins():
    stock = json.loads((LINK / "ui_draw/images.json").read_text())
    closure = json.loads((LINK / "cf_overlay/closure.json").read_text())
    parents = {k: sha for k, sha, *_ in closure if Path(k).name in PARENTS}
    if len(stock) != 105 or len(parents) != 4 or stock.keys() & parents.keys():
        raise ValueError("unexpected WebKit input set")
    return {k: v["sha256"] for k, v in stock.items()}, parents


def scan(roots, wanted):
    remaining = {sha: name for name, sha in wanted.items()}
    found = {}
    for root in roots:
        if not root.is_dir():
            raise NotADirectoryError(root)
        for base, dirs, files in os.walk(root):
            dirs[:] = sorted(d for d in dirs if d != ".git")
            for filename in sorted(files):
                path = Path(base) / filename
                if not path.is_file():
                    continue
                with path.open("rb") as f:
                    # Thin little-endian ARM64 Mach-O. Ignore build objects.
                    header = f.read(16)
                    if header[:8] != bytes.fromhex("cffaedfe0c000001"):
                        continue
                    if header[12:16] == b"\x01\0\0\0":
                        continue
                    f.seek(0)
                    sha = hashlib.file_digest(f, "sha256").hexdigest()
                if sha in remaining:
                    found[remaining.pop(sha)] = str(path.resolve())
                    if not remaining:
                        return found
    return found


def recover(out, roots):
    stock, parents = pins()
    wanted = stock | parents
    found = scan(roots, wanted)
    out.mkdir()
    missing = {k: v for k, v in wanted.items() if k not in found}

    def write(name, data):
        (out / name).write_text(json.dumps(data, indent=2) + "\n")

    write("inventory.json", {"found": found, "missing": missing})
    print(
        f"stock {len(stock.keys() & found.keys())}/{len(stock)}, "
        f"parents {len(parents.keys() & found.keys())}/{len(parents)}"
    )
    if stock.keys() & missing.keys():
        return False
    # draw.inputs always takes Swift Core from this exact runtime path.
    core = out / "runtime/install/lib/swift/libswiftCore.dylib"
    core.parent.mkdir(parents=True)
    core.symlink_to(found[CORE])
    layout = []
    for key in stock:
        if key != CORE:
            layout.extend(
                ["--interp" if key == DYLD else "--image", key + "=" + found[key]]
            )
    write("layout.json", layout)
    if missing:
        return False
    write("paths.json", {k: found[k] for k in parents})
    return True


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path, help="fresh output directory")
    parser.add_argument("roots", type=Path, nargs="+")
    args = parser.parse_args()
    raise SystemExit(0 if recover(args.out, args.roots) else 1)
