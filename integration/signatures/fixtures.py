# SPDX-License-Identifier: Apache-2.0
"""Add a one-slot ad-hoc SuperBlob to the project-built unsigned C06 main."""
import hashlib
import struct
import sys
from pathlib import Path

PAGE = 4096
IDENT = b"c06prog\0"


def signature(image, text_size, flags=2, slot=0, extra=b""):
    hashes = b"".join(hashlib.sha256(image[i:i + PAGE]).digest()
                      for i in range(0, len(image), PAGE))
    # CodeDirectory v0x20400, CS_ADHOC, SHA-256,
    # executable segment at file offset zero, CS_EXECSEG_MAIN_BINARY.
    special = b""
    if slot:
        # Special slots precede slot zero in reverse order.
        special = hashlib.sha256(extra).digest() + bytes(32 * (slot - 1))
    start = 88 + len(IDENT) + len(special)
    directory = struct.pack(
        ">9I4B4I4Q", 0xfade0c02, start + len(hashes), 0x20400, flags,
        start, 88, slot, len(hashes) // 32, len(image), 32, 2, 0, 12,
        0, 0, 0, 0, 0, 0, text_size, 1,
    ) + IDENT + special + hashes
    if slot:
        at = 28 + len(directory)
        return (
            struct.pack(">7I", 0xFADE0CC0, at + len(extra), 2, 0, 28, slot, at)
            + directory
            + extra
        )
    return struct.pack(">5I", 0xfade0cc0, 20 + len(directory), 1, 0, 20) + directory


def build(out):
    base = bytearray((out / "c06prog").read_bytes())
    count, size = struct.unpack_from("<II", base, 16)
    cursor = 32
    link = entry = text_size = first_section = None
    for _ in range(count):
        cmd, length = struct.unpack_from("<II", base, cursor)
        if cmd == 0x19:
            name = base[cursor + 8:cursor + 24].rstrip(b"\0")
            if name == b"__LINKEDIT":
                link = cursor
            if name == b"__TEXT":
                text_size, = struct.unpack_from("<Q", base, cursor + 48)
                first_section, = struct.unpack_from("<I", base, cursor + 72 + 48)
        elif cmd == 0x80000028:
            entry, = struct.unpack_from("<Q", base, cursor + 8)
        elif cmd == 0x1d:
            raise ValueError("C06 baseline already signed")
        cursor += length
    if (None in (link, entry, text_size, first_section) or cursor != 32 + size
            or cursor + 32 > first_section or any(base[cursor:cursor + 32])
            or not first_section <= entry < text_size):
        raise ValueError("unexpected C06 layout or insufficient header padding")

    vm_size, offset, file_size = struct.unpack_from("<QQQ", base, link + 32)
    if offset + file_size != len(base):
        raise ValueError("expected final __LINKEDIT")
    base.extend(bytes(-len(base) % 16))
    blob_size = 20 + 88 + len(IDENT) + 32 * ((len(base) + PAGE - 1) // PAGE)
    extent = len(base) + blob_size - offset
    if extent > vm_size:
        raise ValueError("signature exceeds rounded __LINKEDIT")
    struct.pack_into("<Q", base, link + 48, extent)
    command = struct.pack("<4I", 0x1d, 16, len(base), blob_size)
    variants = {
        "signed": command,
        "malformed": struct.pack("<II", 0x1d, 8),
        "duplicate": command * 2,
        "outside": struct.pack("<4I", 0x1d, 16, len(base), blob_size + 1),
    }
    for name, commands in variants.items():
        image = base.copy()
        struct.pack_into("<II", image, 16, count + (2 if name == "duplicate" else 1),
                         size + len(commands))
        image[cursor:cursor + len(commands)] = commands
        image.extend(signature(image, text_size))
        (out / ("c06prog." + name)).write_bytes(image)
        if name == "signed":
            covered = image[: len(base)]
            for profile, flags in (("linker", 0x20002), ("runtime", 0x10002), ("unmarked", 0), ("unknown", 0x80000002)):
                (out / ("c06prog." + profile)).write_bytes(
                    covered + signature(covered, text_size, flags)
                )
            # Present empty dictionaries differ from absent entitlement blobs.
            for profile, slot, magic, payload in [
                ("xml", 5, 0xFADE7171, b"<plist><dict/></plist>"),
                ("der", 7, 0xFADE7172, bytes.fromhex("7005020101b000")),
            ]:
                extra = struct.pack(">II", magic, len(payload) + 8) + payload
                prefix = covered.copy()
                added = 8 + slot * 32 + len(extra)
                if extent + added > vm_size:
                    raise ValueError("entitlement exceeds rounded __LINKEDIT")
                struct.pack_into("<Q", prefix, link + 48, extent + added)
                struct.pack_into("<I", prefix, cursor + 12, blob_size + added)
                blob = signature(prefix, text_size, slot=slot, extra=extra)
                (out / ("c06prog." + profile)).write_bytes(prefix + blob)
            image[entry] ^= 1
            (out / "c06prog.tampered").write_bytes(image)


if __name__ == "__main__":
    build(Path(sys.argv[1]))
