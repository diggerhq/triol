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
tstart, dyld, l04, jq, out, *build = sys.argv[1:]
if hashlib.sha256(Path(jq).read_bytes()).hexdigest() != corpus['artifact']['sha256']:
    sys.exit('wrong jq artifact')


def attempt(label, images, argv):
    cmd = [tstart, '--out', out, '--main', '/bin/jq', '--image', '/bin/jq=' + jq,
           '--interp', '/usr/lib/dyld=' + dyld, '--image', kernel + '=' + l04,
           '--slide', '/bin/jq=0x100000000', '--slide', kernel + '=0x200000000']
    for path, file in images:
        cmd.extend(['--image', f'{path}={file}'])
    for arg in argv:
        cmd.extend(['--arg', arg])
    p = subprocess.run(cmd, capture_output=True, text=True, timeout=20)
    if p.returncode != 1:
        sys.exit(f'{label}: unexpected exit {p.returncode} {p.stderr}')
    print(label, p.stdout.strip())


paths = [system['install_name'], *dict.fromkeys(system['reexports'])]
paths.remove(kernel)
# Empty slots isolate store capacity without claiming image availability.
attempt('capacity', [(path, '/dev/null') for path in paths], ['jq'])
if build:
    # Prefer final images. Fail closed on absent or ambiguous install names.
    core = [system['install_name'], '/usr/lib/libobjc.A.dylib',
            '/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation',
            '/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation']
    staged = []
    for path in dict.fromkeys(paths + core):
        image, = [r['image'] for r in rows if r['install_name'] == path
                  and 'firstpass' not in r['image'] and not r['image'].endswith('_arm64')]
        file = Path(build[0]) / image
        if not file.is_file():
            sys.exit(f'missing {file}')
        staged.append((path, file))
        if len(staged) == len(paths):
            attempt('libSystem', staged, corpus['cases'][0]['argv'])
    attempt('core', [(p, dict(staged)[p]) for p in dict.fromkeys(core + paths)], corpus['cases'][0]['argv'])
# Isolate executable parsing from the dependency graph, including signed input.
for case in corpus['cases']:
    attempt(case['id'], [], case['argv'])
