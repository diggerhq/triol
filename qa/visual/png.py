"""Minimal PNG reader/writer (standard library only).

Reads 8-bit greyscale, grey+alpha, RGB, RGBA and palette PNGs, non-interlaced,
with all five filter types. Writes 8-bit RGBA. Images are `Image` objects with
a flat bytearray of RGBA pixels, row-major.
"""
from __future__ import annotations

import struct
import zlib

SIG = b"\x89PNG\r\n\x1a\n"


class PNGError(ValueError):
    pass


class Image:
    __slots__ = ("w", "h", "px")

    def __init__(self, w: int, h: int, px: bytearray | None = None):
        if w <= 0 or h <= 0:
            raise ValueError("empty image")
        self.w, self.h = w, h
        self.px = bytearray(w * h * 4) if px is None else px
        if len(self.px) != w * h * 4:
            raise ValueError("pixel buffer size mismatch")

    def get(self, x: int, y: int) -> tuple[int, int, int, int]:
        i = (y * self.w + x) * 4
        p = self.px
        return p[i], p[i + 1], p[i + 2], p[i + 3]

    def set(self, x: int, y: int, rgba) -> None:
        i = (y * self.w + x) * 4
        self.px[i:i + 4] = bytes(rgba)

    def copy(self) -> "Image":
        return Image(self.w, self.h, bytearray(self.px))


def _paeth(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    return b if pb <= pc else c


def decode(data: bytes) -> Image:
    if data[:8] != SIG:
        raise PNGError("not a PNG")
    pos, idat, ihdr, plte, trns = 8, [], None, None, None
    while pos < len(data):
        if pos + 8 > len(data):
            raise PNGError("truncated chunk header")
        n, typ = struct.unpack(">I4s", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + n]
        crc = data[pos + 8 + n:pos + 12 + n]
        if len(body) != n or len(crc) != 4:
            raise PNGError("truncated chunk")
        if struct.unpack(">I", crc)[0] != zlib.crc32(typ + body) & 0xFFFFFFFF:
            raise PNGError(f"bad CRC in {typ!r}")
        pos += 12 + n
        if typ == b"IHDR":
            ihdr = struct.unpack(">IIBBBBB", body)
        elif typ == b"PLTE":
            plte = body
        elif typ == b"tRNS":
            trns = body
        elif typ == b"IDAT":
            idat.append(body)
        elif typ == b"IEND":
            break
    if ihdr is None:
        raise PNGError("no IHDR")
    w, h, depth, ctype, comp, filt, interlace = ihdr
    if depth != 8 or comp != 0 or filt != 0 or interlace != 0:
        raise PNGError(f"unsupported PNG: depth={depth} interlace={interlace}")
    chans = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}.get(ctype)
    if chans is None:
        raise PNGError(f"unsupported colour type {ctype}")
    raw = zlib.decompress(b"".join(idat))
    stride = w * chans
    if len(raw) != h * (stride + 1):
        raise PNGError("IDAT size mismatch")
    out = bytearray(w * h * 4)
    prev = bytearray(stride)
    for y in range(h):
        ft = raw[y * (stride + 1)]
        line = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        if ft == 1:
            for i in range(chans, stride):
                line[i] = (line[i] + line[i - chans]) & 255
        elif ft == 2:
            for i in range(stride):
                line[i] = (line[i] + prev[i]) & 255
        elif ft == 3:
            for i in range(stride):
                a = line[i - chans] if i >= chans else 0
                line[i] = (line[i] + ((a + prev[i]) >> 1)) & 255
        elif ft == 4:
            for i in range(stride):
                a = line[i - chans] if i >= chans else 0
                c = prev[i - chans] if i >= chans else 0
                line[i] = (line[i] + _paeth(a, prev[i], c)) & 255
        elif ft != 0:
            raise PNGError(f"bad filter {ft}")
        o = y * w * 4
        for x in range(w):
            s = x * chans
            if ctype == 6:
                out[o:o + 4] = line[s:s + 4]
            elif ctype == 2:
                out[o:o + 3] = line[s:s + 3]
                out[o + 3] = 255
            elif ctype == 0:
                v = line[s]
                out[o:o + 4] = bytes((v, v, v, 255))
            elif ctype == 4:
                v = line[s]
                out[o:o + 4] = bytes((v, v, v, line[s + 1]))
            else:
                k = line[s]
                if plte is None or 3 * k + 3 > len(plte):
                    raise PNGError("palette index out of range")
                out[o:o + 3] = plte[3 * k:3 * k + 3]
                out[o + 3] = trns[k] if trns and k < len(trns) else 255
            o += 4
        prev = line
    return Image(w, h, out)


def encode(img: Image) -> bytes:
    stride = img.w * 4
    raw = bytearray()
    for y in range(img.h):
        raw.append(0)
        raw += img.px[y * stride:(y + 1) * stride]

    def chunk(t: bytes, b: bytes) -> bytes:
        return struct.pack(">I", len(b)) + t + b + struct.pack(">I", zlib.crc32(t + b) & 0xFFFFFFFF)

    return (SIG + chunk(b"IHDR", struct.pack(">IIBBBBB", img.w, img.h, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b""))


def read(path: str) -> Image:
    with open(path, "rb") as f:
        return decode(f.read())


def write(path: str, img: Image) -> None:
    with open(path, "wb") as f:
        f.write(encode(img))
