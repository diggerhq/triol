"""Every unsupported export must start `mov x16|w16, #id; brk #0x4c05`."""
import re, subprocess, sys
lib = sys.argv[1]
want = {}
for line in open('src/unsupported.c'):
    m = re.match(r'U\((\w+), (\d+)\)', line)
    if m:
        want['_' + m.group(1)] = int(m.group(2))
dis = subprocess.run(['llvm-objdump', '-d', '--no-show-raw-insn', lib],
                     check=True, capture_output=True, text=True).stdout
body, name = {}, None
for line in dis.splitlines():
    m = re.match(r'^[0-9a-f]+ <(\w+)>:', line)
    if m:
        name = m.group(1)
        body[name] = []
    elif name and '\t' in line:
        body[name].append(' '.join(line.split('\t', 1)[1].split()))
bad = []
for sym, id_ in want.items():
    ins = [i.split(' ;')[0] for i in body.get(sym, [])[:2]]
    # `mov w16` zero-extends into x16, so both forms carry the id.
    if ins[1:] != ['brk #0x4c05'] or ins[0] not in (
            f'mov x16, #0x{id_:x}', f'mov w16, #0x{id_:x}'):
        bad.append((sym, ins))
traps = sum(i == 'brk #0x4c05' for b in body.values() for i in b)
if bad or traps != len(want):
    sys.exit(f'trap check failed: {bad} traps={traps} want={len(want)}')
print(f'{len(want)} unsupported exports trap with their ids')
