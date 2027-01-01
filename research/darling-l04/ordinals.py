"""Cross-check llvm-nm's kernel attribution with raw Mach-O nlist ordinals."""
from struct import unpack_from

from facts import L04, darling_private


def ordinal_imports(path):
    data = path.read_bytes()
    magic, cpu, subtype, kind, count, size, flags = unpack_from("<7I", data)
    if (magic, cpu, subtype, kind) != (0xfeedfacf, 0x100000c, 0, 6):
        raise ValueError(f"expected a thin arm64 dylib: {path}")
    pos = 32
    providers = [None]  # SELF
    symtab = None
    for _ in range(count):
        cmd, length = unpack_from("<II", data, pos)
        if length < 8 or pos + length > 32 + size:
            raise ValueError("bad load command")
        # LOAD, LOAD_WEAK, REEXPORT, LOAD_UPWARD and LAZY_LOAD.
        if cmd in (0xc, 0x80000018, 0x8000001f, 0x80000023, 0x20):
            offset, = unpack_from("<I", data, pos + 8)
            start = pos + offset
            providers.append(data[start:data.index(b"\0", start, pos + length)].decode())
        elif cmd == 2:
            symtab = unpack_from("<4I", data, pos + 8)
        pos += length
    if pos != 32 + size or not symtab:
        raise ValueError("missing or malformed symbol table")
    offset, n, strings, length = symtab
    if strings + length > len(data) or offset + n * 16 > len(data):
        raise ValueError("truncated symbols")
    symbols, private = set(), set()
    for i in range(n):
        idx, typ, _, desc, _ = unpack_from("<IBBHQ", data, offset + i * 16)
        if typ != 1:  # N_UNDF | N_EXT
            continue
        start = strings + idx
        name = data[start:data.index(b"\0", start, strings + length)].decode()
        if darling_private(name):
            private.add(name)
        ordinal = desc >> 8
        if not flags & 0x80 or ordinal in (0, 254, 255):  # flat or special
            continue
        if providers[ordinal] == L04["INSTALL_NAME"]:
            symbols.add(name)
    return symbols, private
