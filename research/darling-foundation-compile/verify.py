"""Offline invariants and full replay comparison. No network or git needed here."""
import csv
import hashlib
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from profile import HERE, classify, profile

results = HERE / 'results'


def rows(name):
    with (results / name).open() as stream:
        return list(csv.DictReader(stream, delimiter='\t'))


def require(condition, message):
    if not condition:
        raise ValueError(message)


def check(report):
    units = rows('units.tsv')
    original = 'part\tfile\terror\n'
    compiled = set()
    expected = set()
    for row in units:
        f, error = row['file'], row['error']
        part = f.split('/')[0].replace('darling-cocotron', 'darling-coreautolayout')
        original += f'{part}\t{f}\t{error}\n'
        change = profile(f)
        require(row['class'] == classify(f, error) and row['profile'] == change, f)
        if change == 'blocked':
            require(row['outcome'] == 'failed', f)
            continue
        require(row['outcome'] == 'object', f)
        compiled.add(f)
        if not change.endswith('.patch'):
            expected.update((f, name) for name in change.split())
        for name, header in [('compare', 'compare.h'), ('checked-add', 'checkint.h')]:
            if name in change.split():
                lines = (HERE / 'shims' / header).read_text().splitlines()
                expected.update((f, f'{header}:{i+1}') for i in range(len(lines)))
    require(hashlib.sha256(original.encode()).hexdigest() ==
            '9e64d356e7d20553e8bb9394b8c3eb608d79d6ae303bb99572939b98972ef97e',
            'N01-3 failure table drift')
    require({'darling-corefoundation/' + f for f in ['CFRuntime.c', 'NSInvocation.m']}
            <= compiled, 'missing required object')
    controls = rows('controls.tsv')
    require(len(controls) == len(expected) and
            {(r['file'], r['removed']) for r in controls if r['error'].startswith('error: ')}
            == expected, 'missing removal diagnostic')
    require(report['compiled'] == 457 + len(compiled), 'compiled count')
    closure = report['closure']
    require(report['total'] == 517 == report['compiled'] + closure['objects_failed'], 'pool size')
    delta = rows('symbols.tsv')
    groups = {name: {r['symbol'] for r in delta if r['change'] == name}
              for name in ['defined', 'resolved', 'unresolved']}
    require(sum(map(len, groups.values())) == len(delta), 'duplicate or unknown change')
    require({'_CFGetTypeID', '_OBJC_CLASS_$_NSInvocation'} <= groups['defined']
            and len(groups['defined']) == report['defined'], 'definitions')
    require(groups['resolved'] <= groups['defined'] and
            not groups['unresolved'] & groups['defined'], 'symbol classification')
    require(report['before'] == 626 and report['unresolved'] == closure['counts']['unresolved']
            == 626 - len(groups['resolved']) + len(groups['unresolved']), 'closure count')


report = json.loads((results / 'summary.json').read_text())
check(report)
try:
    check(dict(report, compiled=report['compiled'] + 1))
except ValueError as exc:
    if str(exc) != 'compiled count':
        raise
else:
    sys.exit('accepted edited count')
if len(sys.argv) == 2:
    for name in ['summary.json', 'units.tsv', 'controls.tsv', 'symbols.tsv']:
        require((Path(sys.argv[1]) / name).read_bytes() == (results / name).read_bytes(),
                'rebuild drift: ' + name)
    print('Fresh rebuild matches all four results')
print(f"{report['compiled']}/517 objects, {report['unresolved']} unresolved, edited count rejected")
