#!/usr/bin/env python3
"""Coordinator only. Native command semantics, never same-binary evidence."""
import hashlib
import json
from pathlib import Path
import platform
import subprocess
import sys
import tempfile

if sys.platform != "darwin" or platform.machine() != "arm64":
    sys.exit("requires an authorized arm64 Mac")
data = json.loads(Path(__file__).with_name("cases.json").read_text())
with tempfile.TemporaryDirectory() as tmp:
    for name, text in data["files"].items():
        path = Path(tmp, name)
        path.parent.mkdir(exist_ok=True)
        path.write_text(text)
    for case in data["cases"]:
        args = case["argv"]
        p = subprocess.run(args, cwd=tmp, env={"LC_ALL": "C"}, capture_output=True)
        print(json.dumps(dict(v=0, macos=platform.mac_ver()[0], argv=args,
                              sha256=hashlib.sha256(Path(args[0]).read_bytes()).hexdigest(),
                              status=p.returncode, stdout=p.stdout.hex(), stderr=p.stderr.hex())))
