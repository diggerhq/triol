"""Check the emitted Mach-O text, without invoking a host Security library."""
from pathlib import Path
import struct
import sys

obj = Path(sys.argv[1]).read_bytes()
magic, cpu, _, kind, count = struct.unpack_from('<5I', obj)
assert (magic, cpu, kind) == (0xfeedfacf, 0x100000c, 1)
offset = 32
for _ in range(count):
    cmd, length = struct.unpack_from('<II', obj, offset)
    if cmd == 0x19:  # LC_SEGMENT_64, first section
        section = offset + 72
        assert obj[section:section+16].rstrip(b'\0') == b'__text'
        size, start = struct.unpack_from('<QI', obj, section + 40)
        pair = struct.pack('<II', 0xd4000001 | (0x1051 << 5), 0xd4200000 | (0x5302 << 5))
        assert obj[start:start+size] == pair * 15
        print('PASS arm64 Mach-O, 15 unsupported trap pairs')
        break
    offset += length
else:
    sys.exit('missing guest text')
