#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Prepare a private #878 CPU display harness with four pinned DejaVu fonts."""
import hashlib
from pathlib import Path
import subprocess
import sys

BASE = "9fa68f444fc0dfe2aec9d371157820947cbaee5e"
FONTS = {
    "regular": ("DejaVuSans", "ae7b7855e115a5966d8b1b3f80f254ccc117ec86f9965e202ee2940453837280"),
    "bold": ("DejaVuSans-Bold", "5c1247acef7f2b8522a31742c76d6adcb5569bacc0be7ceaa4dc39dd252ce895"),
    "mono": ("DejaVuSansMono", "c805f9436dbc268644c1d9584f01a601a653e028e08fd74b9b949f6cf8304d88"),
    "mono-bold": ("DejaVuSansMono-Bold", "3a3c502eeff669a231549e80df9f7c49de109bafe303170409e905d0b31a38fe"),
}


def replace(path, old, new):
    source = path.read_text()
    if source.count(old) != 1:
        raise ValueError(f"unexpected source in {path}")
    path.write_text(source.replace(old, new))


def prepare(out, fonts):
    out.mkdir()
    with subprocess.Popen(["git", "-C", Path(__file__).resolve().parents[4], "archive", BASE],
                          stdout=subprocess.PIPE) as archive:
        subprocess.run(["tar", "-xC", out], stdin=archive.stdout, check=True)
        if archive.wait():
            raise RuntimeError("missing CPU guest revision")
    start = out / "runtime/start"
    entries = []
    blocks = 1  # sample/message
    for name, (face, digest) in FONTS.items():
        data = (fonts / (face + ".ttf")).read_bytes()
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"unexpected {face}")
        blocks += (len(data) + 511) // 512
        (start / "fixtures" / (face + ".ttf")).write_bytes(data)
        entries.append(f'            (b"sample/{name}.ttf".as_slice(), '
                       f'include_bytes!("../fixtures/{face}.ttf").as_slice()),')
    # Keep the original per-file bound and reserve a second pool for the fonts.
    if blocks + 800 * 600 * 4 // 512 > 8192:
        raise ValueError("insufficient display space")
    print(f"{blocks} file blocks, {8192 - blocks} free", flush=True)
    limits = out / "kernel/vfs/src/consts.rs"
    replace(limits, "FILE_BLOCKS: usize = MAX_BLOCKS;", "FILE_BLOCKS: usize = 4096;")
    replace(limits, "MAX_BLOCKS: usize = 4096;", "MAX_BLOCKS: usize = 8192;")
    replace(start / "harness/files.rs", "        fs.close(p, fd)\n", """        fs.close(p, fd)?;
        for (name, data) in [
""" + "\n".join(entries) + """
        ] {
            let fd = fs.open(p, AT_FDCWD, name, O_CREAT | O_WRONLY, 0o644)?;
            if fs.write(p, fd, data)? != data.len() { return Err(Errno::ENOSPC.into()); }
            fs.close(p, fd)?;
        }
        Ok(())
""")


if __name__ == "__main__":
    prepare(Path(sys.argv[1]), Path(sys.argv[2]))
