"""Reproduce the first loader refusal, failing closed on a new execution path."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from guest import ROOT, stage

sys.path.insert(0, str(ROOT))
from qa.runner.t0 import PLACEHOLDER, qemu_command

HERE = Path(__file__).resolve().parents[1]
NAME = 'jq-1.8.2-macos-arm64'
CORPUS = '5ef8dc5e70c4d5fd621a11dd50421c4622ff38f6c5905d86e3ebf537b43dc584'
CLOSURE = '7b037610b3c1643f5cac4603fd96c40ad56c7723'
INPUTS = 'dd08a914b918ec9c8bd32cd078f7837d00cfde67'


def digest(data):
    return hashlib.sha256(data).hexdigest()


def pinned(commit, path, sha):
    # A shallow Actions checkout may not have the open predecessor's objects.
    local = ROOT / path
    if local.exists() and digest(local.read_bytes()) == sha:
        return local.read_bytes()
    git = subprocess.run(['git', 'show', f'{commit}:{path}'], cwd=ROOT,
                         capture_output=True)
    data = git.stdout if not git.returncode else subprocess.check_output([
        'curl', '-fsSL', '--retry', '2',
        f'https://raw.githubusercontent.com/diggerhq/triol/{commit}/{path}'])
    if digest(data) != sha:
        raise ValueError(f'pin mismatch: {path}')
    return data


def inputs():
    raw = (ROOT / f'qa/external/cases/{NAME}.json').read_bytes()
    if digest(raw) != CORPUS:
        raise ValueError('review disclosed corpus before packing')
    corpus = json.loads(raw)
    closure = json.loads(pinned(CLOSURE, 'research/jq-closure/closure.json',
                               '4ce6f7a5d8fe8d2bc1949894277b7084284414c881912f12711a3c447681a7b2'))
    probes = pinned(INPUTS, 'integration/jq-inputs/evidence.jsonl',
                    '2182053e52ed7bd1b957d1dffaa157babaf39828dad78aaae56ddf26074d5c95')
    boots = [json.loads(line) for line in probes.splitlines()]
    if closure['sha256'] != corpus['artifact']['sha256']:
        raise ValueError('closure is for a different executable')
    for case in corpus['cases']:
        data = {'stdin': bytes.fromhex(case['stdin_hex'])}
        for fixture in case['fixtures']:
            data[fixture['path']] = bytes.fromhex(fixture['hex'])
        trace = ''.join(f'{k} {len(v)} {digest(v)}\n' for k, v in data.items())
        matches = [b for b in boots if b['case'] == case['id']]
        if (len({b['challenge'] for b in matches}) != 2 or
                any(b['stdout'] != [trace, trace] for b in matches)):
            raise ValueError(f"D03-2 transport mismatch: {case['id']}")
    return corpus['cases'], closure


def boot(work, elf, index, case, supplied, closure):
    page = work / 'selector'
    page.write_bytes(bytes([index, int(not supplied)]) + bytes(14))
    cmd, _ = qemu_command(elf, 0x41000000)
    serial = subprocess.check_output([a.replace(PLACEHOLDER, str(page)) for a in cmd],
                                     stdin=subprocess.DEVNULL, timeout=case['timeout_s'])
    print(case['id'], serial.decode('ascii'), sep='\n', flush=True)
    lines = serial.decode('ascii').splitlines()
    start = lines.index('T0 BOOT 14')
    if any(line.startswith('T0 ') for line in lines[:start]):
        raise ValueError('unexpected early record')
    trace = lines[start:]
    refusal = re.fullmatch(
        r'TIROL DIAG REFUSED launch=1 status=fail pages=0 Load\(Plan\(PlanError '
        r'\{ image: "/bin/target", kind: (\w+), detail: "([^"]+)" \}\)\)', trace[3])
    if not refusal:
        raise ValueError('new first stop: inspect serial before classifying')
    kind, detail = refusal.groups()
    provider, = closure['dylibs']
    path = provider['path']
    if supplied:
        symbol, sep, library = detail.partition(' in ')
        if kind != 'UnresolvedSymbol' or not sep or library != path:
            raise ValueError(detail)
        entry, = [i for i in closure['imports'] if i['symbol'] == symbol and
                  i['lib_ordinal'] == provider['ordinal'] and i['status'] == 'missing']
        owner = entry['likely_owner']
        fault = 'UNRESOLVED_SYMBOL'
    else:
        if (kind, detail) != ('MissingDylib', path):
            raise ValueError('wrong missing-provider control')
        owner = 'D03-3'
        fault = 'MISSING_DYLIB'
    if trace != ['T0 BOOT 14', 'TIROL DIAG BASELINE frames=0 tables=0',
                 f'TIROL DIAG INPUT index={index} provider={str(supplied).lower()}',
                 trace[3], 'T0 START 1', f'T0 FAULT 1 {fault}', 'T0 CLEAN 0 0', 'T0 END']:
        raise ValueError('inconsistent refusal, selector or cleanup')
    return dict(case=case['id'], supplied=supplied, fault=fault, detail=detail,
                owner=owner, trace_sha256=digest(('\n'.join(trace)+'\n').encode()))


def verify(expected, actual):
    if expected != actual:
        raise ValueError('table does not reproduce')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--table', type=Path, default=HERE / 'table.json')
    parser.add_argument('--emit', type=Path, help='write a fresh candidate outside Git')
    args = parser.parse_args()
    cases, closure = inputs()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        subprocess.run(['research/targets/acquire.sh', NAME, work], check=True)
        subprocess.run(['sh', 'integration/dynamic/fixtures/build.sh', work / 'images'], check=True)
        elf = stage(work, cases)
        for f in [elf, work / 'images/libSystem.B.dylib', work / 'images/target.bin']:
            print(f.name, digest(f.read_bytes()))
        if digest((work / 'images/target.bin').read_bytes()) != closure['sha256']:
            raise ValueError('embedded program digest mismatch')
        rows = [boot(work, elf, i, c, True, closure) for i, c in enumerate(cases)]
        rows.append(boot(work, elf, 0, cases[0], False, closure))
    result = dict(v=0, corpus_sha256=CORPUS, binary_sha256=closure['sha256'],
                  closure=CLOSURE, inputs=INPUTS, provider=closure['dylibs'][0], rows=rows)
    fake = json.loads(json.dumps(result))
    fake['rows'][0]['detail'] = 'invented export'
    try:
        verify(fake, result)
    except ValueError:
        print('rejected false first cause')
    else:
        raise RuntimeError('false cause accepted')
    if args.emit:
        with args.emit.open('x') as out:
            json.dump(result, out, indent=2)
            out.write('\n')
    verify(json.loads(args.table.read_text()), result)
    print(f'{len(cases)} refusals reproduced, missing-dylib control verified')


if __name__ == '__main__':
    main()
