"""Check guest.o: every `pending` symbol in guest.S is an exported arm64
Mach-O function made of the unsupported SVC and a hard stop, in order."""
from pathlib import Path
import re
import struct
import sys

obj = Path(sys.argv[1]).read_bytes()
names = re.findall(r'^pending (\w+)$', Path(sys.argv[2]).read_text(), re.M)
pair = struct.pack('<II', 0xd4000001 | (0x1051 << 5), 0xd4200000 | (0x4e07 << 5))
magic, cpu, _, kind, count = struct.unpack_from('<5I', obj)
assert (magic, cpu, kind) == (0xfeedfacf, 0x100000c, 1), 'not an arm64 Mach-O object'
offset, text, symbols = 32, None, {}
for _ in range(count):
    cmd, length = struct.unpack_from('<II', obj, offset)
    if cmd == 0x19:  # LC_SEGMENT_64, first section is __text
        section = offset + 72
        assert obj[section:section + 16].rstrip(b'\0') == b'__text'
        size, start = struct.unpack_from('<QI', obj, section + 40)
        text = obj[start:start + size]
    elif cmd == 0x2:  # LC_SYMTAB
        symoff, nsyms, stroff, _ = struct.unpack_from('<4I', obj, offset + 8)
        for i in range(nsyms):
            strx, ntype, sect, _, value = struct.unpack_from('<IBBHQ', obj, symoff + 16 * i)
            name = obj[stroff + strx:obj.index(b'\0', stroff + strx)].decode()
            if ntype == 0x0f and sect == 1:  # N_SECT | N_EXT
                symbols[name] = value
    offset += length
assert text == pair * len(names), 'text is not one trap pair per symbol'
for i, name in enumerate(names):
    assert symbols.get('_' + name) == 8 * i, f'bad symbol {name}'
assert len(symbols) == len(names), 'unexpected exported symbols'
print(f'PASS arm64 Mach-O, {len(names)} exported T0 UNSUPPORTED trap pairs')
