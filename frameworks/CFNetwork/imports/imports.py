"""Fetch each pinned recipe through I01 into a NEW directory, then re-check it.
usage: imports.py OUT_DIR. Prints one PASS/FAIL line per package; exit 1 if any failed."""
import json
from pathlib import Path
import subprocess
import sys

here = Path(__file__).resolve().parent
tool = here.parents[2] / 'policy/imports/imports.py'
root = Path(sys.argv[1]).resolve()
root.mkdir()
failed = 0
for package in ('nghttp2', 'curl'):
    spec = here / (package + '.json')
    name = json.loads(spec.read_text())['name']
    cmd = [sys.executable, '-I', str(tool), '--root', str(root), '--json']
    r = subprocess.run(cmd + ['import', str(spec)], capture_output=True, text=True)
    if r.returncode == 0:
        r = subprocess.run(cmd + ['check', 'third_party/' + name], capture_output=True, text=True)
    ok = r.returncode == 0
    failed += not ok
    print(('PASS ' if ok else 'FAIL ') + package)
    if not ok:
        try:
            errors = json.loads(r.stdout)['errors']
            codes = sorted({f"{e['code']} {e.get('msg', '')}" for e in errors})
            print(f'  {len(errors)} errors: ' + '; '.join(codes))
        except (ValueError, KeyError):
            print((r.stdout + r.stderr)[-3000:])
sys.exit(1 if failed else 0)
