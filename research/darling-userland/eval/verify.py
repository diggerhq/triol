"""Check this failed evaluation, including all negative claims. Apache-2.0."""
import hashlib
import json
import os
from pathlib import Path
import sys
import subprocess

here = Path(__file__).resolve().parent
root = here.parents[2]


def check(ok, what):
    if not ok:
        sys.exit('REJECT: ' + what)


def read(path):
    return json.loads(path.read_text())


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


table = read(here.parent / 'table.json')
result = read(here / 'results.json')
corpus = read(root / 'qa/external/cases/jq-1.8.2-macos-arm64.json')
reference = read(root / 'qa/external/expected/jq-1.8.2-macos-arm64.summary.json')
check(reference['native_status'] == 'native' and
      reference['artifact_sha256'] == corpus['artifact']['sha256'] == result['jq_sha256'],
      'reference mismatch')
check(result['darling_rev'] == table['darling_rev'] and
      table['darling_rev'] in (here.parent / 'build.sh').read_text(), 'revision mismatch')
images = [r['image'] for r in table['rows']]
check(len(set(images)) == len(images) == 398, 'unexpected table')
check(result['rows'] == [dict(image=name, loads_on_tirol='not-run', g3_cli='not-run')
                         for name in images], 'missing, duplicate or unobserved row')
cases = [case['id'] for case in corpus['cases']]
check(set(cases) == set(reference['cases']) and len(cases) == 15, 'case coverage')
check(result['jq_preflight'] == {k: 'thread_local_variables' for k in cases},
      'unexpected jq result')
built = [k for k in images if k not in result['unreproduced']]
check(result['unreproduced'] == [k for k in images if k not in built], 'rejection list')
check(result['counts'] == dict(built=len(built), loads=0, g3_passes=0,
                               t0_unsupported=0, not_run=len(images)), 'counts')
build_pass = len(built) == len(images) and result['failure_log_matches']
check(build_pass, 'final checkpoint must reproduce all 398 rows and the recorded failure')
check(result['verdict'] == dict(build='PASS', load_and_g3='FAIL',
                                negative_control='PASS', guest_evidence='FAIL'), 'grade')
lines = (here / 'observed.txt').read_text().splitlines()
capacity, jq, probe = lines[:3]
check('too many entries' in capacity and 'thread_local_variables' in jq and
      'libsystem_kernel.dylib' in probe and 'cmd: 29' in probe, 'host observations')
expected_logs = {'core.log', 'libSystem.log', 'i02-probe', 'i02-controls', 'preflight', 'logs/build.log',
                 'logs/submodules.txt', 'check.log', 'run.log', 'inventory.json', 'logs/ninja.log',
                 'c05/run_s1/serial.txt', 'c05/run_s2/serial.txt',
                 'l04/guest-48000000/serial.txt', 'l04/guest-4c000000/serial.txt'}
check(expected_logs <= result['logs'].keys(), 'incomplete log manifest')
check(len(lines) == 19 and {lines[i] for i in range(3, 19, 4)} ==
      {p for p in expected_logs if p.endswith('serial.txt')}, 'control coverage')
check(digest(here / 'observed.txt') == result['excerpt_sha256'], 'changed excerpts')
if 'EVIDENCE' in os.environ:
    logs = Path(os.environ['EVIDENCE'])
    for name, sha in result['logs'].items():
        check(digest(logs / name) == sha, name)
    pins = [' '.join(line.removeprefix('-').split()[:2]) for line in
            (logs / 'logs/submodules.txt').read_text().splitlines()]
    check(pins == (here.parent / 'submodules.lock').read_text().splitlines(), 'submodule revisions')
    report = (logs / 'check.log').read_text()
    check('PASS negative: unreproduced row rejected by name' in report, 'negative control')
    reproduced = subprocess.run(
        [sys.executable, '-I', str(here.parent / 'verify.py'), str(here.parent / 'table.json'),
         str(logs / 'inventory.json'), str(logs / 'logs/ninja.log')],
        capture_output=True, text=True)
    check(reproduced.returncode == int(not build_pass) and reproduced.stdout and
          report.endswith(reproduced.stdout), 'build verification')
    prefix = 'REJECT not reproduced by build: '
    check([line[len(prefix):] for line in reproduced.stdout.splitlines() if line.startswith(prefix)]
          == result['unreproduced'], 'unreproduced rows')
    check(('REJECT failure not in build log:' not in reproduced.stdout)
          == result['failure_log_matches'], 'recorded failures')
    failures = [line.split()[1] for line in (logs / 'logs/ninja.log').read_text(
        errors='replace').splitlines() if line.startswith('FAILED: ')]
    check(failures == ['src/external/darling-dmg/hdiutil'], 'unexpected Ninja failures')
    check(len(read(logs / 'inventory.json')['images']) == 885, 'inventory size')
    controls = (logs / 'i02-controls').read_text()
    check('RESULT PASS (25 steps, 0 failed)' in controls and 'RESULT PASS 23/23' in controls,
          'control failure')
    staging = (logs / 'libSystem.log').read_text().splitlines()
    check(staging[:2] == [capacity, capacity.replace('capacity ', 'libSystem ')],
          'real libSystem staging')
    core = (logs / 'core.log').read_text().splitlines()
    check(core[:2] == staging[:2] and
          core[2] == capacity.replace('capacity ', 'core ').replace('libcommonCrypto', 'libsystem_blocks')
          and core[3:] == (logs / 'preflight').read_text().splitlines()[1:],
          'core stack staging')
    actual = (logs / 'preflight').read_text().splitlines()
    check(actual[:2] == lines[:2] and (logs / 'i02-probe').read_text().splitlines()[-1] == probe,
          'host excerpts')
    check(actual[1:] == [key + ' ' + jq.split(' ', 1)[1] for key in cases], 'jq refusal')
    for i in range(3, 19, 4):
        serial = (logs / lines[i]).read_text().splitlines()
        check([serial[0], *serial[-2:]] == lines[i+1:i+4], 'serial excerpt')
        check(not any(x.startswith('T0 UNSUPPORTED ') for x in serial), 'unexpected T0')
    print('PASS full log verification')
print('PASS evidence consistency only, I02 FAIL')
