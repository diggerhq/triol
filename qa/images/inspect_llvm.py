"""Second inspector: LLVM's Mach-O reader (llvm-objdump --macho --private-headers).

LLVM is an external, independently written reader. It judges only the declaration layer
(is this well-formed Mach-O?) and reports the declared segment map and thread pc. It knows
nothing of the Tirol v0 profile, so policy rejections must still read as well-formed here.
"""

import os
import re
import shutil
import subprocess

OBJDUMP = os.environ.get("LLVM_OBJDUMP") or shutil.which("llvm-objdump") or "llvm-objdump"
PERM = {"---": 0, "r--": 1, "-w-": 2, "rw-": 3, "--x": 4, "r-x": 5, "-wx": 6, "rwx": 7}


def version():
    out = subprocess.run([OBJDUMP, "--version"], capture_output=True, text=True).stdout
    m = re.search(r"LLVM version (\S+)", out)
    return m.group(1) if m else out.strip().splitlines()[0]


def inspect(path):
    """Return {"status": "ok"|"malformed", "error": str, "segments": [...], "pc": int|None}."""
    r = subprocess.run([OBJDUMP, "--macho", "--private-headers", path], capture_output=True, text=True)
    if r.returncode != 0 or "truncated or malformed" in r.stderr or "is not an object file" in r.stdout + r.stderr:
        return dict(status="malformed", error=(r.stderr.strip() or r.stdout.strip()).split("\n")[0].split("error: ")[-1], segments=[], pc=None, cmds=[])
    segs, pcs, cmds, cur = [], [], [], None
    for line in r.stdout.splitlines():
        t = line.split()
        if not t:
            continue
        if t[0] == "cmd":
            cmds.append(t[1])
            cur = {} if t[1] == "LC_SEGMENT_64" else None
            if cur is not None:
                segs.append(cur)
        elif cur is not None and t[0] in ("vmaddr", "vmsize", "fileoff", "filesize"):
            cur[t[0]] = int(t[1], 0)
        elif cur is not None and t[0] in ("maxprot", "initprot"):
            cur[t[0]] = PERM.get(t[1], t[1])
        m = re.search(r"\bpc (0x[0-9a-f]+)", line)
        if m:
            pcs.append(int(m.group(1), 16))
    return dict(status="ok", error="", cmds=cmds, pc=pcs[0] if len(pcs) == 1 else None,
                segments=[dict(file_offset=f"{s['fileoff']:x}", file_size=f"{s['filesize']:x}", va=f"{s['vmaddr']:x}",
                               memory_size=f"{s['vmsize']:x}", initial=s["initprot"], maximum=s["maxprot"])
                          for s in segs])
