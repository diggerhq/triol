"""Extend the pinned build in scratch after verifying its 510 objects."""
import hashlib
import json
from pathlib import Path
import runpy
import subprocess
import sys

here = Path(__file__).resolve().parent
work = Path(sys.argv[1]).resolve()
cf = work / 'src/darling-corefoundation'
base = work / 'research/darling-foundation-compile'
build = runpy.run_path(str(base / 'build.py'))
subprocess.run([sys.executable, '-I', base / 'verify.py'], check=True)
for name in ('symbols.tsv', 'units.tsv', 'controls.tsv'):
    if (work / 'out' / name).read_bytes() != (base / 'results' / name).read_bytes():
        sys.exit('predecessor drift: ' + name)
actual, expected = [json.loads((folder / 'summary.json').read_text())
                    for folder in (work / 'out', base / 'results')]
print('compiler:', actual['compiler'], 'reference:', expected['compiler'])
for summary in (actual, expected):
    if 'clang version 19.1.7' not in summary.pop('compiler'):
        sys.exit('expected clang 19.1.7')
if actual != expected:
    sys.exit('predecessor summary drift')


def inventory():
    return {p.name: hashlib.sha256(p.read_bytes()).digest()
            for p in (work / 'work/obj/darling-foundation').glob('*.o')}


def symbols(obj):
    return set(subprocess.check_output(['llvm-nm', '-g', '-j', obj], text=True).split())


before = inventory()
if len(before) != 510:
    sys.exit('expected 510 baseline objects')
jobs = build['jobs']
ns = jobs['darling-corefoundation/NSInvocation.m']
gs = jobs['darling-corefoundation/GSFFIInvocation.m']
if not {'_OBJC_CLASS_$_NSInvocation', '_objc_setForwardHandler', '___invoke__',
        '__CF_forwarding_prep_0'} <= symbols(ns['obj']):
    sys.exit('missing NSInvocation forwarding surface')
subprocess.run(['git', 'apply', '--unidiff-zero', here / 'objc4.patch'], cwd=cf, check=True)
cmd = gs['cmd']
flags = build['flags']['frame']
for enabled in (False, True):
    options = flags + (['-DTIROL_OBJC4_FRAME'] if enabled else [])
    result = build['compile_one'](dict(gs, cmd=cmd[:-4] + options + cmd[-4:]))
    if not enabled:
        if result['ok'] or "duplicate member '_frame'" not in result['error']:
            sys.exit(result)
        print('without overlay:', result['error'])
    elif '_OBJC_CLASS_$_GSFFIInvocation' not in result['syms']:
        sys.exit(result)
surface = symbols(gs['obj'])
if '_OBJC_CLASS_$_NSInvocation' not in surface or any(
        s.startswith(('_ffi_', '_cifframe', '_objc_setForwardHandler')) for s in surface):
    sys.exit('unexpected GS forwarding dependencies')
after = inventory()
if after.pop(Path(gs['obj']).name, None) is None or after != before:
    sys.exit('object inventory changed outside GSFFIInvocation')
print('511/517 arm64 MH_OBJECTs, all 510 predecessor objects byte-identical')
for source, entry in [('CFForwardingPrep.S', '__CF_forwarding_prep_0'),
                      ('NSInvoke-x86.S', '___invoke__')]:
    obj = work / (source + '.o')
    subprocess.run(['clang', '-target', 'arm64-apple-macosx11', '-c', cf / source,
                    '-o', obj], check=True)
    if entry not in symbols(obj):
        sys.exit('missing ' + entry)
    print(source, entry)
