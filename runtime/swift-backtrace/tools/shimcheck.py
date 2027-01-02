#!/usr/bin/env python3
"""Tirol L15-3: compare every #define in host/tirol_mach_host.h with the
same macro in the pinned xnu headers (whitespace- and comment-insensitive).
A macro defined more than once in xnu (kernel vs user #if branches) passes
when the shim equals one of its definitions.
Original (Apache-2.0).  Usage: shimcheck.py SHIM_H XNU_DIR"""
import os, re, sys

SRCS = ['osfmk/mach/' + h for h in ('message.h', 'port.h', 'kern_return.h', 'ndr.h', 'boolean.h')]
SKIP = {'TIROL_MACH_HOST_H', 'TRUE', 'FALSE'}   # guard; TRUE/FALSE come from machine/boolean.h


def defines(text):
    text = re.sub(r'/\*.*?\*/', ' ', text, flags=re.S)
    text = re.sub(r'\\\n', ' ', text)
    out = {}
    for m in re.finditer(r'^[ \t]*#[ \t]*define[ \t]+(\w+(?:\([^)]*\))?)[ \t]*(.*)$', text, re.M):
        out.setdefault(m.group(1), set()).add(re.sub(r'\s+', '', m.group(2)))
    return out


def main(shim, xnu):
    mine = defines(open(shim).read())
    ref = {}
    for s in SRCS:
        for k, v in defines(open(os.path.join(xnu, s)).read()).items():
            ref.setdefault(k, set()).update(v)
    bad = 0
    for k, vs in mine.items():
        v = min(vs)
        if k.split('(')[0] in SKIP:
            continue
        if v not in ref.get(k, ()):
            bad += 1
            print('MISMATCH %s: shim %r, xnu %r' % (k, v, ref.get(k)))
    print('shimcheck: %d macros compared, %d mismatches' % (len([k for k in mine if k.split('(')[0] not in SKIP]), bad))
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main(*sys.argv[1:]))
