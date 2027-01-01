#!/usr/bin/env python3
"""Ad-hoc sign a thin arm64 Mach-O executable in place (stdlib only, shares no code with
the Rust crate). CodeDirectory 0x20400, SHA-256, 4 KiB pages, CS_ADHOC, empty requirement
set in slot 2, exec segment = __TEXT (main binary). The signature goes at the end of the
file inside __LINKEDIT; __LINKEDIT's vmsize stays a multiple of 16 KiB.

  adhoc_sign.py FILE IDENT
"""
import hashlib, struct, sys

LC_SEGMENT_64, LC_CODE_SIGNATURE = 0x19, 0x1D
PAGE_SHIFT, VM_PAGE = 12, 0x4000


def sign(path, ident):
    b = bytearray(open(path, "rb").read())
    magic, cpu, _, ftype, ncmds, sizeofcmds, _, _ = struct.unpack_from("<IIIIIIII", b, 0)
    assert magic == 0xFEEDFACF and cpu == 0x0100000C and ftype == 2, "thin arm64 executable only"
    off, segs, first_data = 32, {}, len(b)
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", b, off)
        assert cmd != LC_CODE_SIGNATURE, "already signed"
        if cmd == LC_SEGMENT_64:
            name = b[off + 8:off + 24].rstrip(b"\0").decode()
            segs[name] = off
            fileoff, filesize = struct.unpack_from("<QQ", b, off + 40)
            nsect = struct.unpack_from("<I", b, off + 64)[0]
            for i in range(nsect):
                s = off + 72 + 80 * i
                soff = struct.unpack_from("<I", b, s + 48)[0]
                if soff:
                    first_data = min(first_data, soff)
        off += size
    assert off + 16 <= first_data, "no room for LC_CODE_SIGNATURE"
    le = segs["__LINKEDIT"]
    le_fileoff = struct.unpack_from("<Q", b, le + 40)[0]
    text_size = struct.unpack_from("<Q", b, segs["__TEXT"] + 48)[0]

    sig_off = (len(b) + 15) & ~15
    b += bytes(sig_off - len(b))
    n_code = (sig_off + (1 << PAGE_SHIFT) - 1) >> PAGE_SHIFT
    req = struct.pack(">III", 0xFADE0C01, 12, 0)
    idb = ident.encode() + b"\0"
    hdr_len, n_special = 88, 2
    ident_off = hdr_len
    hash_off = ident_off + len(idb) + 32 * n_special
    cd_len = hash_off + 32 * n_code
    sb_len = 12 + 2 * 8 + cd_len + len(req)
    sig_size = (sb_len + 15) & ~15

    # Header edits first: they are inside the hashed range.
    struct.pack_into("<II", b, off, LC_CODE_SIGNATURE, 16)
    struct.pack_into("<II", b, off + 8, sig_off, sig_size)
    struct.pack_into("<II", b, 16, ncmds + 1, sizeofcmds + 16)
    le_filesize = sig_off + sig_size - le_fileoff
    struct.pack_into("<QQ", b, le + 32, (le_filesize + VM_PAGE - 1) & ~(VM_PAGE - 1), 0)
    struct.pack_into("<Q", b, le + 48, le_filesize)

    code = bytes(b[:sig_off])
    specials = hashlib.sha256(req).digest() + bytes(32)  # stored highest slot first: -2, -1
    pages = b"".join(hashlib.sha256(code[i:i + (1 << PAGE_SHIFT)]).digest()
                     for i in range(0, sig_off, 1 << PAGE_SHIFT))
    cd = struct.pack(">IIIIIIIIIBBBBIIIIQQQQ", 0xFADE0C02, cd_len, 0x20400, 0x2, hash_off, ident_off,
                     n_special, n_code, sig_off, 32, 2, 0, PAGE_SHIFT, 0, 0, 0, 0, 0, 0, text_size, 1)
    assert len(cd) == hdr_len
    cd += idb + specials + pages
    assert len(cd) == cd_len
    sb = struct.pack(">III", 0xFADE0CC0, sb_len, 2)
    sb += struct.pack(">II", 0, 12 + 16) + struct.pack(">II", 2, 12 + 16 + cd_len)
    sb += cd + req
    b += sb + bytes(sig_size - sb_len)
    open(path, "wb").write(b)
    print("adhoc_sign %s cdhash %s" % (path.rsplit("/", 1)[-1], hashlib.sha256(cd).hexdigest()[:40]))


if __name__ == "__main__":
    sign(sys.argv[1], sys.argv[2])
