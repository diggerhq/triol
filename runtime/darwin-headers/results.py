"""Exercise I03's verifier on an inflated count, then evaluate the real gates."""
import json
from pathlib import Path
import subprocess
import sys

out = Path(sys.argv[1])
table = json.loads((out / 'table.json').read_text())
first = table['rows'][0]
first['compiled'] += 1
bad = out / 'inflated.json'
bad.write_text(json.dumps(table))
r = subprocess.run([sys.executable, sys.argv[2], 'verify', out, bad], capture_output=True, text=True)
if r.returncode != 1 or 'table counts' not in r.stdout:
    raise SystemExit('expected I03 count rejection: ' + r.stdout + r.stderr)
print(r.stdout.strip())
first['compiled'] -= 1
here = Path(__file__).resolve().parent
inventory = json.loads((out / 'inventory.json').read_text())
failures = []
profiles = json.loads((here / 'flags.json').read_text())['releases']
if set(profiles) != {lib['tag'] for lib in inventory['libraries']}:
    failures.append('incomplete release set')
if sum(len(lib['units']) for lib in inventory['libraries']) != 1463:
    failures.append('unit count differs from pinned I03')
if [row['tag'] for row in table['rows']] != [lib['tag'] for lib in inventory['libraries']]:
    failures.append('table does not cover the inventory')
for lib in inventory['libraries']:
    for unit in lib['units']:
        if '/runtime/darwin-headers/' in unit.get('error', ''):
            failures.append(f"{lib['name']} {unit['unit']}: {unit['error']}")
        name = unit.get('missing_header')
        if name and (name == 'libc-features.h' or name.startswith('sys/_types/') or (here / name).is_file()):
            failures.append(f"{lib['name']} {unit['unit']}: missing {name}")
for row in table['rows']:
    name, built, total = row['name'], row['compiled'], row['units']
    print(f'{name}: {built}/{total}')
    if (name == 'Libc' and built < 300) or (name in ('libplatform', 'libpthread') and built * 2 < total):
        failures.append(f'{name} below compile target')
if failures:
    raise SystemExit('BLOCKED: ' + ', '.join(failures))
