"""Generate a little-endian UCKeyboardLayout for a fixed US ANSI keyboard."""
import struct

# Virtual key codes in physical row order. No dead keys or state transitions.
rows = [
    ([50,18,19,20,21,23,22,26,28,25,29,27,24], "`1234567890-=", "~!@#$%^&*()_+"),
    ([12,13,14,15,17,16,32,34,31,35,33,30,42], "qwertyuiop[]\\", "QWERTYUIOP{}|"),
    ([0,1,2,3,5,4,38,40,37,41,39], "asdfghjkl;'", 'ASDFGHJKL:"'),
    ([6,7,8,9,11,45,46,43,47,44], "zxcvbnm,./", "ZXCVBNM<>?"),
    ([36,48,49,51,53], "\r\t \b\x1b", "\r\t \b\x1b"),
]
# One fallback keyboard type. Offsets are bytes from the layout header.
layout = bytearray(struct.pack("<HHII7I", 0x1002, 0x100, 0, 1, 0, 0, 40, 304, 0, 0, 0))
layout += struct.pack("<HHI", 0x3001, 0, 256)
for mods in range(256):
    shift = int(bool(mods & 0x22))
    caps = int(bool(mods & 4))
    layout.append(shift + 2 * caps)
layout += struct.pack("<HHI4I", 0x4001, 128, 4, 328, 584, 840, 1096)
for state in range(4):
    table = [0xffff] * 128
    for codes, plain, shifted in rows:
        assert len(codes) == len(plain) == len(shifted)
        for code, lo, hi in zip(codes, plain, shifted):
            upper = bool(state & 1) ^ (lo.isalpha() and bool(state & 2))
            table[code] = ord(hi if upper else lo)
    layout += struct.pack("<128H", *table)
print(",".join(map(str, layout)))
