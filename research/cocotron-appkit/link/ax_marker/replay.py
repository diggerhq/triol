# SPDX-License-Identifier: Apache-2.0
"""Boot only the independent marker client and its pinned runtime closure."""

import sys
from pathlib import Path
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from link.cf_overlay.boot import draw, replay

runtime, layout, tstart, kernel, out = (Path(x).resolve() for x in sys.argv[1:])
pins, files = draw.inputs(SimpleNamespace(runtime=runtime, layout=layout))
name = "/usr/lib/libTirolAXMarkers.dylib"
files[name] = str(out / "libTirolAXMarkers.dylib")
pins[name] = {"s1": "0x118000000", "s2": "0x73b400000"}
client = out / "client"
needed = set()
todo = [draw.DYLD, name]
while todo:
    key = todo.pop()
    if key in needed:
        continue
    if key not in pins:
        raise ValueError(f"unverified dependency {key}")
    needed.add(key)
    image = draw.probe.macho.read(Path(files[key]).read_bytes())
    todo.extend(dep["name"] for dep in image["dylibs"])

replay(
    tstart,
    kernel,
    out,
    "/bin/markers",
    client,
    {k: v for k, v in pins.items() if k in needed},
    files,
)
for slide in ("s1", "s2"):
    log = (out / slide / "serial.log").read_text()
    draw.require(slide, log.splitlines().count("markers passed"), 1)
