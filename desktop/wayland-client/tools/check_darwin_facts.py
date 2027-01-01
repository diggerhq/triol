#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Check the L05 stand-in headers against vectors/darwin-facts.json and
against the Darwin constants already on main in kernel/vfs (independent
source, written by other tickets).

  check_darwin_facts.py [--include DIR] [--facts FILE] [--repo DIR]

Fails when a header #define is missing from the facts file, differs from it,
or differs from a kernel/vfs constant or errno of the same name.  Exit 0 pass,
1 fail.
"""
import argparse, json, os, re, sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DEF = re.compile(r'#define ([A-Z_0-9]+) +\(?(-?(?:0x)?[0-9a-fA-F]+)\)?\s*$', re.M)


def header_values(inc):
    vals = {}
    for root, _, files in os.walk(inc):
        for f in files:
            if f.endswith('.h'):
                for m in DEF.finditer(open(os.path.join(root, f)).read()):
                    vals[m.group(1)] = int(m.group(2), 0)
    return vals


def kernel_values(repo):
    vals = {}
    consts = os.path.join(repo, 'kernel/vfs/src/consts.rs')
    errno = os.path.join(repo, 'kernel/vfs/src/errno.rs')
    if os.path.exists(consts):
        for m in re.finditer(r'const ([A-Z_0-9]+): *[a-z0-9]+ *= *(-?(?:0x)?[0-9a-fA-F_]+);',
                             open(consts).read()):
            vals[m.group(1)] = int(m.group(2).replace('_', ''), 0)
    if os.path.exists(errno):
        for m in re.finditer(r'^\s+(E[A-Z0-9]+) = (\d+),', open(errno).read(), re.M):
            vals[m.group(1)] = int(m.group(2))
    return vals


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--include', default=os.path.join(HERE, 'tests/stubs/darwin-sdk/include'))
    ap.add_argument('--facts', default=os.path.join(HERE, 'vectors/darwin-facts.json'))
    ap.add_argument('--repo', default=os.path.dirname(os.path.dirname(HERE)))
    a = ap.parse_args()
    hdr = header_values(a.include)
    facts = {f['name']: f['value'] for f in json.load(open(a.facts))['facts']}
    kern = kernel_values(a.repo)
    bad = []
    for k, v in sorted(hdr.items()):
        if k not in facts:
            bad.append(f'{k}={v}: not in darwin-facts.json')
        elif facts[k] != v:
            bad.append(f'{k}: header {v}, facts {facts[k]}')
        if k in kern and kern[k] != v:
            bad.append(f'{k}: header {v}, kernel/vfs {kern[k]}')
    for k in sorted(set(facts) - set(hdr)):
        bad.append(f'{k}: in facts, not in headers')
    cross = sorted(set(hdr) & set(kern))
    if not kern:
        bad.append('kernel/vfs constants not found (cross-check impossible)')
    for b in bad:
        print('FAIL', b)
    print(('FACTS FAIL' if bad else 'FACTS PASS') +
          f' ({len(hdr)} constants, {len(cross)} cross-checked with kernel/vfs)')
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main())
