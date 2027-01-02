#!/usr/bin/env python3
"""Tirol L15-3: msgh_id and Request-layout table for MIG subsystems.

Original (Apache-2.0). Independent of migcom: it reads the .defs (after the
C preprocessor, the same cpp run tools/mig.sh feeds migcom) and derives, per
routine, the message id (subsystem base + position, `skip` counted) and the
user-side `__Request__<routine>_t` layout for arm64 with MIG's 4-byte
packing. The committed vector is vectors/mig-table.json.

  migtable.py derive GEN/cpp POLICY_JSON > vectors/mig-table.json
  migtable.py check TABLE GEN CC [CFLAGS...]

`check` compares the table with generated headers:
  ids     - the `subsystem_to_name_map_<subsystem>` table in each header
  layout  - sizeof/offsetof of each __Request__ struct, measured by compiling
            a probe for the target with CC CFLAGS (-I GEN/include first)
Every mismatch is printed by routine name; exit 1 on any mismatch.

A routine whose name contains an A11 forbidden marker (policy/provenance/
policy.json) is kept in the table by msgh_id only ("withheld"); `check`
skips header entries with those ids. Today: one task routine (marker
dyld-shared-cache), pending a coordinator allow entry.
"""
import json, os, re, subprocess, sys, tempfile

# --- tokenizer / statements -------------------------------------------------

TOK = re.compile(r'\s+|(//[^\n]*)|(/\*.*?\*/)|("[^"]*")|(<[^<>;\s]*>)|(-?\d+)|([A-Za-z_][A-Za-z_0-9]*)|(.)', re.S)


def tokens(text):
    text = '\n'.join(l for l in text.split('\n') if not l.lstrip().startswith('#'))
    out = []
    for m in TOK.finditer(text):
        if m.group(1) or m.group(2) or not m.group(0).strip():
            continue
        out.append(m.group(0))
    return out


def statements(toks):
    st, depth = [], 0
    for t in toks:
        if t == ';' and depth == 0:
            if st:
                yield st
            st = []
            continue
        if t == '(':
            depth += 1
        elif t == ')':
            depth -= 1
        st.append(t)
    if st:
        yield st


# --- types ----------------------------------------------------------------

# MACH_MSG_TYPE_* names and their inline size in bytes (arm64); None = port.
BASIC = {
    'MACH_MSG_TYPE_BOOLEAN': 4, 'MACH_MSG_TYPE_INTEGER_16': 2, 'MACH_MSG_TYPE_INTEGER_32': 4,
    'MACH_MSG_TYPE_INTEGER_64': 8, 'MACH_MSG_TYPE_CHAR': 1, 'MACH_MSG_TYPE_BYTE': 1,
    'MACH_MSG_TYPE_INTEGER_8': 1, 'MACH_MSG_TYPE_REAL_32': 4, 'MACH_MSG_TYPE_REAL_64': 8,
    'MACH_MSG_TYPE_STRING': 1, 'MACH_MSG_TYPE_STRING_C': 1,
}
PORTS = {'MACH_MSG_TYPE_' + p for p in (
    'MOVE_RECEIVE', 'MOVE_SEND', 'MOVE_SEND_ONCE', 'COPY_SEND', 'MAKE_SEND', 'MAKE_SEND_ONCE',
    'PORT_RECEIVE', 'PORT_SEND', 'PORT_SEND_ONCE')} | {'polymorphic'}
ANNOT = {'ctype', 'cusertype', 'cservertype', 'intran', 'outtran', 'destructor',
         'intranpayload', 'outtranpayload'}
PACK = 4   # MIG's `#pragma pack(4)` around every message struct


class Unsupported(Exception):
    pass


def T(kind, **kw):
    kw['kind'] = kind
    return kw


def size_align(t):
    k = t['kind']
    if k == 'scalar':
        return t['size'], min(t['size'], PACK)
    if k == 'array':   # fixed inline array/struct of scalars
        s, a = size_align(t['elem'])
        return s * t['n'], a
    raise Unsupported(k)


def num(toks):
    """Integer expression in a bound, e.g. `93+1` (MIG accepts + - * / and parens)."""
    e = ''.join(toks)
    if not re.fullmatch(r'[0-9+\-*/() ]+', e):
        raise Unsupported('bound ' + e)
    return int(eval(e.replace('/', '//'), {'__builtins__': {}}))


def parse_spec(toks, types):
    toks = list(toks)
    for i, t in enumerate(toks):   # drop ctype:/intran:... annotations
        if t.lower() in ANNOT and i + 1 < len(toks) and toks[i + 1] == ':':
            toks = toks[:i]
            break
    if not toks:
        raise Unsupported('empty type')
    h = toks[0]
    if h == '^':
        inner = parse_spec(toks[1:], types)
        if inner['kind'] in ('ool', 'var', 'unbounded'):
            return T('ool', elem=inner['elem'])
        return T('ool_fixed', elem=inner)
    if h in ('array', 'c_string', 'struct'):
        j = toks.index(']')
        dims = toks[2:j]
        rest = toks[j + 1:]
        if h == 'c_string':
            if dims[:2] == ['*', ':']:
                return T('cstring_var', n=num(dims[2:]))
            return T('cstring', n=num(dims))
        assert rest[0] == 'of', toks
        elem = parse_spec(rest[1:], types)
        if h == 'struct':
            return T('array', n=num(dims), elem=elem)
        if not dims:
            return T('unbounded', elem=elem)
        if dims[:2] == ['*', ':']:
            return T('var', n=num(dims[2:]), elem=elem)
        if dims == ['*']:
            return T('unbounded', elem=elem)
        return T('array', n=num(dims), elem=elem)
    if h == '(':   # old style (MACH_MSG_TYPE_X, bits[, dealloc])
        return parse_spec([toks[1]], types)
    if len(toks) > 1 and all(t in PORTS or t == '|' for t in toks):
        return T('port')   # e.g. MAKE_SEND_ONCE | polymorphic
    if len(toks) != 1:
        raise Unsupported('type ' + ' '.join(toks))
    if h in PORTS:
        return T('port')
    if h == 'MACH_MSG_TYPE_PORT_NAME':
        return T('scalar', size=4)
    if h in BASIC:
        return T('scalar', size=BASIC[h])
    if h in types:
        return types[h]
    raise Unsupported('unknown type ' + h)


# --- routines ---------------------------------------------------------------

DIRS = {'in', 'out', 'inout', 'requestport', 'replyport', 'sreplyport', 'ureplyport',
        'waittime', 'msgoption', 'msgseqno', 'serveraudittoken', 'serversectoken',
        'userimpl', 'serverimpl'}


def split_args(toks):
    args, cur = [], []
    for t in toks:
        if t == ';':
            if cur:
                args.append(cur)
            cur = []
        else:
            cur.append(t)
    if cur:
        args.append(cur)
    return args


def request_layout(args, types):
    """[(field, offset, size)], struct size for the user-side Request."""
    descs, inline = [], []
    for i, a in enumerate(args):
        d = a[0].lower() if a[0].lower() in DIRS else None
        if d:
            a = a[1:]
        elif i == 0:
            d = 'requestport'
        else:
            d = 'in'
        name = a[0]
        assert a[1] == ':', a
        spec = a[2:]
        flags = []
        if ',' in spec:
            k = spec.index(',')
            flags = [f.lower() for f in spec[k + 1:] if f != ',']
            spec = spec[:k]
        if '=' in spec:
            spec = spec[spec.index('=') + 1:]
        if d == 'out':
            if 'countinout' in flags:
                inline.append((name + 'Cnt', 4, 4))
            continue
        if d not in ('in', 'inout'):
            continue
        t = parse_spec(spec, types)
        k = t['kind']
        if k == 'port':
            descs.append((name, 12))
        elif k in ('ool', 'unbounded'):
            descs.append((name, 16))
            if 'samecount' not in flags:
                inline.append((name + 'Cnt', 4, 4))
        elif k == 'ool_fixed':
            descs.append((name, 16))
        elif k == 'var':
            es, ea = size_align(t['elem'])
            inline.append((name + 'Cnt', 4, 4))
            inline.append((name, es * t['n'], ea))
        elif k == 'cstring':
            inline.append((name, t['n'], 1))
        elif k == 'cstring_var':
            inline.append((name + 'Offset', 4, 4))
            inline.append((name + 'Cnt', 4, 4))
            inline.append((name, t['n'], 1))
        else:
            s, al = size_align(t)
            inline.append((name, s, al))
    fields, off, maxa = [('Head', 0, 24)], 24, 4
    if descs:
        fields.append(('msgh_body', off, 4))
        off += 4
        for n, s in descs:
            fields.append((n, off, s))
            off += s
    if inline:
        fields.append(('NDR', off, 8))
        off += 8
        for n, s, al in inline:
            off = (off + al - 1) // al * al
            fields.append((n, off, s))
            off += s
            maxa = max(maxa, al)
    return fields, (off + maxa - 1) // maxa * maxa


def markers(policy):
    return [(m['id'], bytes.fromhex(m['hex']).decode()) for m in json.load(open(policy))['forbidden_markers']]


def derive(text, marks=()):
    types, subs = {}, []
    sub = None
    for st in statements(tokens(text)):
        kw = st[0].lower()
        if kw == 'subsystem':
            rest = [t for t in st[1:] if t.lower() not in ('kerneluser', 'kernelserver')]
            sub = {'subsystem': rest[0], 'base': int(rest[1]), 'routines': []}
            subs.append(sub)
            nxt = sub['base']
        elif kw == 'type':
            try:
                types[st[1]] = parse_spec(st[3:], types)
            except Unsupported as e:
                types[st[1]] = T('unsupported', why=str(e))
        elif kw == 'skip':
            nxt += 1
        elif kw in ('routine', 'simpleroutine'):
            r = {'name': st[1], 'id': nxt, 'simple': kw == 'simpleroutine'}
            nxt += 1
            hit = [i for i, m in marks if m in st[1]]
            if hit:
                sub['routines'].append({'id': r['id'], 'withheld': 'A11 marker ' + ','.join(hit)})
                continue
            args = split_args(st[3:-1])
            try:
                fields, size = request_layout(args, types)
                r['request'] = {'size': size, 'fields': [list(f) for f in fields]}
            except (Unsupported, KeyError, ValueError, AssertionError) as e:
                r['request'] = None
                r['unsupported'] = str(e) or type(e).__name__
            sub['routines'].append(r)
    assert len(subs) == 1, [s['subsystem'] for s in subs]
    return subs[0]


# --- check against generated headers -----------------------------------------

def header_ids(path, sub):
    txt = open(path).read()
    m = re.search(r'#define\s+subsystem_to_name_map_%s\s*\\\n(.*?)\n\s*\n' % re.escape(sub), txt + '\n\n', re.S)
    if not m:
        return None
    return {n: int(i) for n, i in re.findall(r'\{\s*"(\w+)"\s*,\s*(\d+)\s*\}', m.group(1))}


def probe(items, gen, cc, cflags):
    """items: [(routine, [field...])] -> {routine: [size, off0, sz0, ...]} or str error."""
    # mach_eventlink.h uses types from mach_eventlink_types.h without
    # including it (its .defs imports nothing); callers include it first.
    src = ['#include <mach/mach.h>', '#include <mach/mach_eventlink_types.h>']
    src += ['#include <mach/%s>' % h for h in sorted(os.listdir(os.path.join(gen, 'include/mach')))]
    src.append('#define OFF(s, f) __builtin_offsetof(s, f), sizeof(((s *)0)->f)')
    src.append('const unsigned long long tirol_probe[] = {')
    for r, fl in items:
        s = '__Request__%s_t' % r
        src.append('  sizeof(%s), %s,' % (s, ', '.join('OFF(%s, %s)' % (s, f) for f in fl)))
    src.append('};')
    with tempfile.TemporaryDirectory() as d:
        c = os.path.join(d, 'p.c')
        open(c, 'w').write('\n'.join(src) + '\n')
        p = subprocess.run([cc, '-I', os.path.join(gen, 'include')] + cflags +
                           ['-S', '-o', os.path.join(d, 'p.s'), c], capture_output=True, text=True)
        if p.returncode:
            return p.stderr
        vals = [int(v, 0) for v in re.findall(r'\.quad\s+(\S+)', open(os.path.join(d, 'p.s')).read())]
    out, i = {}, 0
    for r, fl in items:
        n = 1 + 2 * len(fl)
        out[r] = vals[i:i + n]
        i += n
    return out


def check(table, gen, cc, cflags):
    fails, n_id, n_lay = [], 0, 0
    items = []
    for sub in table['subsystems']:
        name = sub['subsystem']
        hp = os.path.join(gen, 'include/mach', sub['header'])
        ids = header_ids(hp, name) if os.path.exists(hp) else None
        if ids is None:
            fails.append('%s: no subsystem_to_name_map_%s in %s' % (sub['header'], name, hp))
            continue
        held = {r['id'] for r in sub['routines'] if 'withheld' in r}
        ids = {n: i for n, i in ids.items() if i not in held}
        want = {r['name']: r['id'] for r in sub['routines'] if 'name' in r}
        for r in sorted(set(want) | set(ids), key=lambda r: want.get(r, ids.get(r))):
            n_id += 1
            if want.get(r) != ids.get(r):
                fails.append('%s: msgh_id table %s, header %s' % (r, want.get(r), ids.get(r)))
        for r in sub['routines']:
            if r.get('request'):
                items.append((r['name'], r['request']))
    res = probe([(r, [f[0] for f in q['fields']]) for r, q in items], gen, cc, cflags)
    if isinstance(res, str):   # some struct/field is missing: find which, one by one
        res = {}
        for r, q in items:
            one = probe([(r, [f[0] for f in q['fields']])], gen, cc, cflags)
            if isinstance(one, str):
                err = [l for l in one.splitlines() if 'error' in l][:1]
                fails.append('%s: Request struct does not match table (%s)' % (r, err[0] if err else 'compile failed'))
            else:
                res.update(one)
    for r, q in items:
        if r not in res:
            continue
        n_lay += 1
        got = res[r]
        if got[0] != q['size']:
            fails.append('%s: sizeof(__Request__%s_t) table %d, header %d' % (r, r, q['size'], got[0]))
        for k, (f, off, sz) in enumerate(q['fields']):
            go, gs = got[1 + 2 * k], got[2 + 2 * k]
            if (go, gs) != (off, sz):
                fails.append('%s: %s offset/size table %d/%d, header %d/%d' % (r, f, off, sz, go, gs))
    return fails, n_id, n_lay


def main(argv):
    if argv[:1] == ['derive']:
        d = argv[1]
        marks = markers(argv[2])
        subs = []
        for f in sorted(os.listdir(d)):
            if f.endswith('.i'):
                s = derive(open(os.path.join(d, f)).read(), marks)
                s['defs'] = f[:-2] + '.defs'
                s['header'] = f[:-2] + '.h'
                subs.append(s)
        json.dump({'comment': 'Derived from xnu .defs by tools/migtable.py derive; see README.',
                   'arch': 'arm64', 'pack': PACK, 'subsystems': subs}, sys.stdout, indent=1)
        sys.stdout.write('\n')
        return 0
    if argv[:1] == ['check']:
        table = json.load(open(argv[1]))
        fails, n_id, n_lay = check(table, argv[2], argv[3], argv[4:])
        nr = sum(len(s['routines']) for s in table['subsystems'])
        nu = sum(1 for s in table['subsystems'] for r in s['routines'] if not r.get('request'))
        for f in fails:
            print('MISMATCH ' + f)
        print('migtable: %d routines; %d ids compared; %d Request layouts compared (%d routines without a derived layout or withheld); %d mismatches'
              % (nr, n_id, n_lay, nu, len(fails)))
        return 1 if fails else 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
