"""Replay v1 and compare guest ramfb with host frames."""
import os
from pathlib import Path
import runpy
import struct
import sys
import tempfile

x = runpy.run_path(str(Path(__file__).resolve().parents[1] / "check.py"))
records = [
    (4,0,1,0), (6,1,0,0), (1,0,20,60), (4,0,2,0),
    (7,0,0,60), (4,0,3,0), (7,0,64,60), (4,0,4,0),
    (6,0,0,0), (4,0,5,0), (5,0,0,0),
]
challenge = os.urandom(16)
page = challenge + struct.pack("<4sHH", b"X3IN", 1, len(records))
page += b"".join(struct.pack("<BBHHH", *r, 0) for r in records)
for i, binary in enumerate(sys.argv[1:]):
    with tempfile.TemporaryDirectory() as work:
        lines, paths = (x["run_guest"](binary, page, work, []) if i else
                        x["run_sim"](binary, page, work))
        frames = x["load_frames"](paths)
        assert "T0 DATA 1 1 " + challenge.hex() in lines and "T0 END" in lines
        assert [l for l in lines if l.startswith("T0 START")] == ["T0 START 1"]
        assert frames[1] == frames[3] == frames[5]
        assert frames[2] == frames[4]
        assert x["pixel"](frames[1], 1, 40) == "1c2733"
        assert x["pixel"](frames[2], 1, 40) == "35506a"
        if i:
            assert frames == host
        else:
            host = frames
        print("PASS launcher hide, hidden click, overlay, leave and restore", binary)
