"""Stage verified subsets in a NEW directory, then run I01 and its checker."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
from urllib.request import urlopen

here = Path(__file__).resolve().parent
tool = here.parents[2] / 'policy/imports/imports.py'
root = Path(sys.argv[1]).resolve()
root.mkdir()
for package in ('apple', 'nss'):
    spec = here / (package + '.json')
    data = json.loads(spec.read_text())
    stage = root / package
    stage.mkdir()
    for name, (source, digest) in data['files'].items():
        with urlopen('https://raw.githubusercontent.com/' + source, timeout=30) as response:
            body = response.read()
        if hashlib.sha256(body).hexdigest() != digest:
            sys.exit('digest mismatch: ' + name)
        (stage / name).write_bytes(body)
    cmd = [sys.executable, str(tool), '--root', str(root)]
    subprocess.run(cmd + ['import', str(spec), '--source', str(stage)], check=True)
    subprocess.run(cmd + ['check', 'third_party/' + data['name']], check=True)
