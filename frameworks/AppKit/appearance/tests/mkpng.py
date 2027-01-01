#!/usr/bin/env python3
"""Writes U10's synthetic PNG fixtures into DIR (original, generated).

Covers stored, fixed and dynamic DEFLATE blocks, all five filters, RGBA,
RGB, grey, grey+alpha and palette types, a 1x/@2x pair, a template pair,
and malformed and unsupported files. Usage: mkpng.py DIR
"""
import os
import struct
import sys
import zlib


def chunk(kind, body):
    return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))


def paeth(a, b, c):
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    return a if pa <= pb and pa <= pc else b if pb <= pc else c


def filt(rows, bpp, kinds):
    out, prev = b"", bytes(len(rows[0]))
    for y, row in enumerate(rows):
        f = kinds[y % len(kinds)]
        enc = bytearray()
        for i, v in enumerate(row):
            a = row[i - bpp] if i >= bpp else 0
            b = prev[i]
            c = prev[i - bpp] if i >= bpp else 0
            pred = [0, a, b, (a + b) // 2, paeth(a, b, c)][f]
            enc.append((v - pred) & 0xFF)
        out += bytes([f]) + bytes(enc)
        prev = row
    return out


def png(w, h, ctype, depth, rows, bpp, level=6, kinds=(0, 1, 2, 3, 4), extra=b"", interlace=0):
    ihdr = struct.pack(">IIBBBBB", w, h, depth, ctype, 0, 0, interlace)
    data = zlib.compress(filt(rows, bpp, kinds), level)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + extra + chunk(b"IDAT", data) + chunk(b"IEND", b"")


def rgba_rows(w, h, seed):
    return [bytes(v for x in range(w) for v in ((x * 37 + seed) & 255, (y * 53 + seed) & 255,
                                                 (x * y + seed) & 255, 255 if (x + y) % 3 else 128))
            for y in range(h)]


def main(d):
    os.makedirs(d, exist_ok=True)
    put = lambda name, b: open(os.path.join(d, name), "wb").write(b)
    # 1x/@2x pair: the same 8x8-point image. Raw bytes for the unit test.
    one, two = rgba_rows(8, 8, 1), rgba_rows(16, 16, 2)
    put("pair.png", png(8, 8, 6, 8, one, 4, level=9))
    put("pair@2x.png", png(16, 16, 6, 8, two, 4, level=0))
    put("pair.rgba", b"".join(one))
    put("pair@2x.rgba", b"".join(two))
    # Every compression level style and filter, RGB.
    rgb = [bytes(v for x in range(33) for v in ((x * 7) & 255, (y * 9) & 255, (x ^ y) & 255)) for y in range(17)]
    for lvl in (0, 1, 9):
        put("rgb%d.png" % lvl, png(33, 17, 2, 8, rgb, 3, level=lvl))
    put("rgb.rgb", b"".join(rgb))
    # Grey, grey+alpha, palette 8-bit and 2-bit with tRNS.
    grey = [bytes((x * 16 + y) & 255 for x in range(16)) for y in range(4)]
    put("grey.png", png(16, 4, 0, 8, grey, 1))
    put("grey.raw", b"".join(grey))
    ga = [bytes(v for x in range(5) for v in (x * 50, 255 - x * 50)) for _ in range(3)]
    put("ga.png", png(5, 3, 4, 8, ga, 2))
    plte = chunk(b"PLTE", bytes([255, 0, 0, 0, 255, 0, 0, 0, 255, 10, 20, 30])) + chunk(b"tRNS", bytes([255, 0]))
    pal = [bytes([0b00011011]) for _ in range(2)]  # indices 0,1,2,3 in 2-bit
    put("pal2.png", png(4, 2, 3, 2, pal, 1, extra=plte))
    # Template pair by naming convention: a filled square mask.
    mask = [bytes(v for x in range(8) for v in (0, 0, 0, 255 if 2 <= x < 6 and 2 <= y < 6 else 0)) for y in range(8)]
    put("dotTemplate.png", png(8, 8, 6, 8, mask, 4))
    # Malformed: bad CRC, truncated, bad filter byte, bad Adler-32.
    good = png(8, 8, 6, 8, one, 4)
    bad = bytearray(good)
    bad[30] ^= 1
    put("badcrc.png", bytes(bad))
    put("truncated.png", good[:len(good) // 2])
    raw = bytearray(filt(one, 4, (0,)))
    raw[0] = 9
    z = zlib.compress(bytes(raw))
    put("badfilter.png", b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 8, 8, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", z) + chunk(b"IEND", b""))
    z = bytearray(zlib.compress(filt(one, 4, (0,))))
    z[-1] ^= 1
    put("badadler.png", b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 8, 8, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", bytes(z)) + chunk(b"IEND", b""))
    # Valid but outside this slice.
    put("interlaced.png", png(8, 8, 6, 8, one, 4, interlace=1))
    deep = [bytes(v for x in range(4) for v in (x, 0, 0, 0, 0, 0, 0xFF, 0xFF)) for _ in range(2)]
    put("deep.png", png(4, 2, 6, 16, deep, 8))
    put("photo.tiff", b"II*\x00synthetic")


if __name__ == "__main__":
    main(sys.argv[1])
