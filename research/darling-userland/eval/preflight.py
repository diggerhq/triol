"""Host-only C05 diagnostics. Never assign a guest outcome from these checks."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys

here = Path(__file__).resolve().parent
root = here.parents[2]
corpus = json.loads((root / 'qa/external/cases/jq-1.8.2-macos-arm64.json').read_text())
rows = json.loads((here.parent / 'table.json').read_text())['rows']
system = next(r for r in rows if r['image'].endswith('/libSystem.B.dylib'))
kernel = '/usr/lib/system/libsystem_kernel.dylib'
tstart, dyld, l04, jq, out = sys.argv[1:]
if hashlib.sha256(Path(jq).read_bytes()).hexdigest() != corpus['artifact']['sha256']:
    sys.exit('wrong jq artifact')


def attempt(label, images, argv):
    cmd = [tstart, '--out', out, '--main', '/bin/jq', '--image', '/bin/jq=' + jq,
           '--interp', '/usr/lib/dyld=' + dyld, '--image', kernel + '=' + l04,
           '--slide', '/bin/jq=0x100000000', '--slide', kernel + '=0x200000000']
    for path in images:
        # Empty slots isolate store capacity without claiming image availability.
        cmd.extend(['--image', path + '=/dev/null'])
    for arg in argv:
        cmd.extend(['--arg', arg])
    p = subprocess.run(cmd, capture_output=True, text=True, timeout=20)
    if p.returncode != 1:
        sys.exit(f'{label}: unexpected exit {p.returncode} {p.stderr}')
    print(label, p.stdout.strip())


paths = [system['install_name'], *dict.fromkeys(system['reexports'])]
paths.remove(kernel)
attempt('capacity', paths, ['jq'])
# Isolate executable parsing from the dependency graph, including signed input.
for case in corpus['cases']:
    attempt(case['id'], [], case['argv'])
