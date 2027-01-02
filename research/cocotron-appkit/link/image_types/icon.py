# SPDX-License-Identifier: Apache-2.0
"""Carry the requested restriction into URL source construction."""
import json
from pathlib import Path
import sys
sys.path.insert(0, str(Path(__file__).resolve().parent))
from prepare import pinned

wk, out = (Path(a).resolve() for a in sys.argv[1:])
path = wk / "Source/WebKit/Shared/Cocoa/WebIconUtilities.mm"
src = pinned(path, "7a7519a5334c15e25d5fb5458d33e95fe1789f242cb2543924ea4fe99a177b91")
call = "CGImageSourceCreateWithURL((CFURLRef)file, 0)"
if src.count(call) != 1:
    raise ValueError(call)
out.mkdir()
target = out / path.name
target.write_text(src.replace(call, "CGImageSourceCreateWithURL((CFURLRef)file, (CFDictionaryRef)options)"))
(out / "overlay.json").write_text(json.dumps({
    "version": 0, "use-external-names": False,
    "roots": [{"type": "file", "name": str(path), "external-contents": str(target)}]
}))
