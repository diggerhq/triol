#!/usr/bin/env python3
"""Q04 fixture generator (original Tirol test code, stdlib only).

Writes the frozen lossless fixture set (PNG, GIF, TIFF, BMP, ICO, ICNS and the
negative controls) into OUTDIR. JPEG and WebP fixtures come from gen_lossy.c, which
calls the pinned libjpeg-turbo / libwebp encoders directly. Every fixture's bytes are
frozen by sha256 in vectors/v0.json; `expected_rgba(name, index)` recomputes the
pixels a correct decoder must return, independently of the C code under test.

  gen.py OUTDIR
"""
import os
import struct
import sys
import zlib


def pattern(w, h, alpha):
    """RGBA8 rows: the one test image, at any size."""
    out = bytearray()
    for y in range(h):
        for x in range(w):
            r = x * 255 // max(w - 1, 1)
            g = y * 255 // max(h - 1, 1)
            b = ((x ^ y) * 16) & 255
            a = 255 - (x + y) * 255 // max(w + h - 2, 1) if alpha else 255
            out += bytes((r, g, b, a))
    return bytes(out)


def gray_pattern(w, h):
    return bytes(((x * 7 + y * 19) & 255) for y in range(h) for x in range(w))


def gray_to_rgba(g):
    return b"".join(bytes((v, v, v, 255)) for v in g)


# ---------------------------------------------------------------- TIFF/EXIF blocks
def tiff_block(entries, le=False, next_ifd=0, base=8):
    """One IFD as bytes for a block whose IFD starts at `base`. entries:
    (tag, type, count, payload-bytes). Returns IFD bytes incl. out-of-line data."""
    e = "<" if le else ">"
    entries = sorted(entries)
    n = len(entries)
    extra_at = base + 2 + 12 * n + 4
    head = struct.pack(e + "H", n)
    extra = b""
    for tag, typ, count, payload in entries:
        if len(payload) <= 4:
            head += struct.pack(e + "HHI", tag, typ, count) + payload.ljust(4, b"\0")
        else:
            head += struct.pack(e + "HHII", tag, typ, count, extra_at + len(extra))
            extra += payload + (b"\0" if len(payload) & 1 else b"")
    return head + struct.pack(e + "I", next_ifd) + extra


def short(v, le=False):
    return struct.pack("<H" if le else ">H", v)


def long_(v, le=False):
    return struct.pack("<I" if le else ">I", v)


def rational(n, d, le=False):
    return struct.pack("<II" if le else ">II", n, d)


def ascii_(s):
    return s.encode() + b"\0"


def exif_block(orientation, make=None):
    ents = [(0x0112, 3, 1, short(orientation))]
    if make:
        ents.append((0x010F, 2, len(make) + 1, ascii_(make)))
    return b"MM\0*" + struct.pack(">I", 8) + tiff_block(ents)


# ---------------------------------------------------------------- PNG
def chunk(t, d):
    return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)


def png(w, h, ctype, depth, rows, extra=(), interlace=0, pre_idat=()):
    """rows(x0, y0, dx, dy) -> raw scanlines (without filter bytes) for a (sub)image."""
    ihdr = struct.pack(">IIBBBBB", w, h, depth, ctype, 0, 0, interlace)
    raw = b""
    if interlace:
        for x0, y0, dx, dy in ((0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)):
            for line in rows(x0, y0, dx, dy):
                raw += b"\0" + line
    else:
        for line in rows(0, 0, 1, 1):
            raw += b"\0" + line
    out = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr)
    for t, d in pre_idat:
        out += chunk(t, d)
    out += chunk(b"IDAT", zlib.compress(raw, 9))
    for t, d in extra:
        out += chunk(t, d)
    return out + chunk(b"IEND", b"")


def rows_rgba(px, w, h, bpp=4, fmt=lambda p: p):
    def rows(x0, y0, dx, dy):
        for y in range(y0, h, dy):
            xs = range(x0, w, dx)
            if not len(xs):
                continue
            yield b"".join(fmt(px[(y * w + x) * bpp:(y * w + x) * bpp + bpp]) for x in xs)
    return rows


# ---------------------------------------------------------------- GIF
def lzw(indices, min_code):
    clear, eoi = 1 << min_code, (1 << min_code) + 1
    out, acc, nbits = bytearray(), 0, 0
    width = min_code + 1

    def emit(code):
        nonlocal acc, nbits
        acc |= code << nbits
        nbits += width
        while nbits >= 8:
            out.append(acc & 255)
            acc >>= 8
            nbits -= 8

    table = {}
    nxt = eoi + 1
    emit(clear)
    cur = None
    for k in indices:
        if cur is None:
            cur = (k,)
            continue
        cand = cur + (k,)
        if cand in table or len(cand) == 1:
            cur = cand
            continue
        emit(table[cur] if len(cur) > 1 else cur[0])
        if nxt < 4096:
            table[cand] = nxt
            nxt += 1
            if nxt > (1 << width) and width < 12:
                width += 1
        else:
            emit(clear)
            table, nxt, width = {}, eoi + 1, min_code + 1
        cur = (k,)
    if cur is not None:
        emit(table[cur] if len(cur) > 1 else cur[0])
    emit(eoi)
    if nbits:
        out.append(acc & 255)
    blocks = b""
    for i in range(0, len(out), 255):
        part = bytes(out[i:i + 255])
        blocks += bytes((len(part),)) + part
    return bytes((min_code,)) + blocks + b"\0"


def gif_palette(colors, size=16):
    colors = list(colors) + [(0, 0, 0)] * (size - len(colors))
    return b"".join(bytes(c) for c in colors)


PAL_A = [(i * 16, 255 - i * 16, (i * 37) & 255) for i in range(16)]
PAL_B = [((i * 53) & 255, (i * 97) & 255, i * 16) for i in range(16)]


def gif_anim():
    """16x12 canvas, global palette A; three frames exercising disposal and
    transparency. Returns (bytes, frames-description) for expected_rgba."""
    W, H = 16, 12
    f0 = [((x + y) % 16) for y in range(H) for x in range(W)]
    f1 = [(0 if (x + y) % 3 == 0 else (x * 2 + y) % 16) for y in range(6) for x in range(8)]  # index 0 transparent
    f2 = [((x * y) % 16) for y in range(4) for x in range(4)]
    out = b"GIF89a" + struct.pack("<HHBBB", W, H, 0x80 | 0x70 | 3, 0, 0) + gif_palette(PAL_A)
    out += b"\x21\xff\x0bNETSCAPE2.0\x03\x01" + struct.pack("<H", 0) + b"\0"
    # frame 0: disposal 1 (leave), delay 10cs
    out += b"\x21\xf9\x04" + bytes((1 << 2,)) + struct.pack("<H", 10) + b"\0\0"
    out += b"\x2c" + struct.pack("<HHHHB", 0, 0, W, H, 0) + lzw(f0, 4)
    # frame 1: 8x6 at (4,3), local palette B, transparent index 0, disposal 2, delay 20cs
    out += b"\x21\xf9\x04" + bytes(((2 << 2) | 1,)) + struct.pack("<H", 20) + b"\0\0"
    out += b"\x2c" + struct.pack("<HHHHB", 4, 3, 8, 6, 0x80 | 3) + gif_palette(PAL_B) + lzw(f1, 4)
    # frame 2: 4x4 at (10,6), no GCE transparency, delay 1cs (clamped to 0.1 s)
    out += b"\x21\xf9\x04" + bytes((1 << 2,)) + struct.pack("<H", 1) + b"\0\0"
    out += b"\x2c" + struct.pack("<HHHHB", 10, 6, 4, 4, 0) + lzw(f2, 4)
    out += b"\x3b"
    frames = [(0, 0, W, H, f0, PAL_A, -1, 1), (4, 3, 8, 6, f1, PAL_B, 0, 2), (10, 6, 4, 4, f2, PAL_A, -1, 1)]
    return out, (W, H, frames)


def gif_composite(desc, upto):
    W, H, frames = desc
    canvas = bytearray(W * H * 4)
    for i, (l, t, w, h, idx, pal, tr, disp) in enumerate(frames[:upto + 1]):
        saved = bytes(canvas)
        for y in range(h):
            for x in range(w):
                v = idx[y * w + x]
                if v == tr:
                    continue
                o = ((t + y) * W + l + x) * 4
                canvas[o:o + 4] = bytes(pal[v]) + b"\xff"
        if i == upto:
            break
        if disp == 2:
            for y in range(h):
                for x in range(w):
                    o = ((t + y) * W + l + x) * 4
                    canvas[o:o + 4] = b"\0\0\0\0"
        elif disp == 3:
            canvas = bytearray(saved)
    return bytes(canvas)


def gif_interlaced():
    W, H = 10, 9
    idx = [((x * 3 + y * 5) % 16) for y in range(H) for x in range(W)]
    order = list(range(0, H, 8)) + list(range(4, H, 8)) + list(range(2, H, 4)) + list(range(1, H, 2))
    stored = [v for y in order for v in idx[y * W:(y + 1) * W]]
    out = b"GIF89a" + struct.pack("<HHBBB", W, H, 0x80 | 0x70 | 3, 0, 0) + gif_palette(PAL_A)
    out += b"\x2c" + struct.pack("<HHHHB", 0, 0, W, H, 0x40) + lzw(stored, 4) + b"\x3b"
    rgba = b"".join(bytes(PAL_A[v]) + b"\xff" for v in idx)
    return out, rgba


# ---------------------------------------------------------------- TIFF files
def tiff_file(pages, le=True):
    """pages: list of (entries-without-strip-tags, pixel-bytes). One strip per page."""
    e = "<" if le else ">"
    out = bytearray((b"II*\0" if le else b"MM\0*") + struct.pack(e + "I", 0))
    ifd_offsets = []
    blobs = []
    for ents, data in pages:
        blobs.append(len(out))
        out += data
        if len(out) & 1:
            out += b"\0"
    for i, (ents, data) in enumerate(pages):
        base = len(out)
        ifd_offsets.append(base)
        full = list(ents) + [(273, 4, 1, long_(blobs[i], le)), (279, 4, 1, long_(len(data), le))]
        # the next-IFD pointer is patched below once the following IFD is placed
        out += tiff_block(full, le=le, next_ifd=0, base=base)
        if len(out) & 1:
            out += b"\0"
    for i, off in enumerate(ifd_offsets):
        nent = struct.unpack(e + "H", out[off:off + 2])[0]
        nxt = ifd_offsets[i + 1] if i + 1 < len(ifd_offsets) else 0
        out[off + 2 + 12 * nent:off + 2 + 12 * nent + 4] = struct.pack(e + "I", nxt)
    out[4:8] = struct.pack(e + "I", ifd_offsets[0])
    return bytes(out)


def tiff_basic(w, h, spp, photometric, le, extra=()):
    ents = [(256, 3, 1, short(w, le)), (257, 3, 1, short(h, le)),
            (258, 3, spp, b"".join(short(8, le) for _ in range(spp))),
            (259, 3, 1, short(1, le)), (262, 3, 1, short(photometric, le)),
            (277, 3, 1, short(spp, le)), (278, 3, 1, short(h, le))]
    return ents + list(extra)


def packbits(data):
    out, i = bytearray(), 0
    while i < len(data):
        j = i
        while j + 1 < len(data) and data[j + 1] == data[i] and j - i < 127:
            j += 1
        if j > i:
            out += bytes((257 - (j - i + 1),)) + bytes((data[i],))
            i = j + 1
        else:
            k = i
            while k < len(data) and k - i < 128 and not (k + 1 < len(data) and data[k + 1] == data[k]):
                k += 1
            k = max(k, i + 1)
            out += bytes((k - i - 1,)) + data[i:k]
            i = k
    return bytes(out)


# ---------------------------------------------------------------- BMP / DIB
def dib(w, h, bpp, pixels_bottom_up_rows, palette=b"", compression=0, header=40, masks=(), top_down=False, ico=False, image_size=None):
    hh = -h if top_down else h
    if ico:
        hh = 2 * h
    ncolors = len(palette) // 4
    body = pixels_bottom_up_rows
    size = len(body) if image_size is None else image_size
    hdr = struct.pack("<IiiHHIIiiII", header, w, hh, 1, bpp, compression, size, 2835, 2835, ncolors, 0)
    if header == 124:
        hdr += b"".join(struct.pack("<I", m) for m in masks) + b"BGRs" + b"\0" * (124 - 60)
    elif masks:
        hdr += b"".join(struct.pack("<I", m) for m in masks)
    return hdr + palette, body


def bmp_file(w, h, bpp, body, palette=b"", **kw):
    hdr, body = dib(w, h, bpp, body, palette, **kw)
    off = 14 + len(hdr)
    return b"BM" + struct.pack("<IHHI", off + len(body), 0, 0, off) + hdr + body


def rows_padded(rows):
    return b"".join(r + b"\0" * ((-len(r)) % 4) for r in rows)


def pack_bits(values, bpp):
    out, acc, n = bytearray(), 0, 0
    for v in values:
        acc = (acc << bpp) | v
        n += bpp
        if n == 8:
            out.append(acc)
            acc, n = 0, 0
    if n:
        out.append(acc << (8 - n))
    return bytes(out)


PAL16 = [((i * 17) & 255, (255 - i * 13) & 255, (i * 71) & 255) for i in range(16)]


def pal_bytes(p):
    return b"".join(bytes((b, g, r, 0)) for r, g, b in p)


def rle8(idx, w, h):
    out = bytearray()
    for y in range(h):  # bottom-up rows
        row = idx[(h - 1 - y) * w:(h - y) * w]
        half = w // 2
        # encoded runs for the first half, an absolute run for the rest
        x = 0
        while x < half:
            j = x
            while j < half and row[j] == row[x] and j - x < 255:
                j += 1
            out += bytes((j - x, row[x]))
            x = j
        rest = row[half:]
        if len(rest) >= 3:
            out += bytes((0, len(rest))) + bytes(rest) + (b"\0" if len(rest) & 1 else b"")
        else:
            for v in rest:
                out += bytes((1, v))
        out += b"\0\0"
    return bytes(out[:-2]) + b"\0\1"


# ---------------------------------------------------------------- ICNS RLE
def icns_rle(plane):
    out, i = bytearray(), 0
    while i < len(plane):
        j = i
        while j < len(plane) and plane[j] == plane[i] and j - i < 130:
            j += 1
        if j - i >= 3:
            out += bytes((0x80 + j - i - 3, plane[i]))
            i = j
        else:
            k = i
            while k < len(plane) and k - i < 128:
                if k + 2 < len(plane) and plane[k] == plane[k + 1] == plane[k + 2]:
                    break
                k += 1
            out += bytes((k - i - 1,)) + bytes(plane[i:k])
            i = k
    return bytes(out)


def planes(rgba, idxs):
    return [bytes(rgba[i::4]) for i in idxs]


def icns_elem(t, d):
    return t + struct.pack(">I", len(d) + 8) + d


# ---------------------------------------------------------------- the set
def build():
    """name -> bytes, plus expected pixels: name -> [rgba or None per image]."""
    files, expect = {}, {}
    P = pattern(16, 12, True)
    Po = pattern(16, 12, False)

    files["png_rgba8.png"] = png(16, 12, 6, 8, rows_rgba(P, 16, 12),
                                 pre_idat=[(b"gAMA", struct.pack(">I", 45455)), (b"sRGB", b"\0"), (b"pHYs", struct.pack(">IIB", 2835, 2835, 1))])
    expect["png_rgba8.png"] = [P]
    files["png_rgb_adam7.png"] = png(13, 11, 2, 8, rows_rgba(pattern(13, 11, False), 13, 11, fmt=lambda p: p[:3]), interlace=1)
    expect["png_rgb_adam7.png"] = [pattern(13, 11, False)]
    G = gray_pattern(9, 7)
    files["png_gray8.png"] = png(9, 7, 0, 8, rows_rgba(G, 9, 7, bpp=1))
    expect["png_gray8.png"] = [gray_to_rgba(G)]
    # Colour-key transparency on a gray image: pixels equal to the key become alpha 0.
    key = G[5]
    files["png_gray_trns.png"] = png(9, 7, 0, 8, rows_rgba(G, 9, 7, bpp=1), pre_idat=[(b"tRNS", struct.pack(">H", key))])
    expect["png_gray_trns.png"] = [b"".join(bytes((v, v, v, 0 if v == key else 255)) for v in G)]
    P16 = pattern(8, 6, True)
    files["png_rgba16.png"] = png(8, 6, 6, 16, rows_rgba(P16, 8, 6, fmt=lambda p: b"".join(bytes((v, v)) for v in p)))
    expect["png_rgba16.png"] = [P16]
    idx = [((x + 2 * y) % 16) for y in range(6) for x in range(10)]
    trns = bytes(255 if i % 4 else 0 for i in range(16))
    files["png_palette_trns.png"] = png(10, 6, 3, 4, lambda x0, y0, dx, dy: (pack_bits(idx[y * 10:(y + 1) * 10], 4) for y in range(6)),
                                        pre_idat=[(b"PLTE", b"".join(bytes(c) for c in PAL16)), (b"tRNS", trns)])
    expect["png_palette_trns.png"] = [b"".join(bytes(PAL16[v]) + bytes((trns[v],)) for v in idx)]
    files["png_exif_orient6.png"] = png(16, 12, 2, 8, rows_rgba(Po, 16, 12, fmt=lambda p: p[:3]), pre_idat=[(b"eXIf", exif_block(6, "Tirol"))])
    expect["png_exif_orient6.png"] = [Po]

    # Negative controls. The truncated PNG ends inside IDAT.
    full = files["png_rgba8.png"]
    cut = full.index(b"IDAT") + 4 + 40
    files["neg_png_truncated.png"] = full[:cut]
    expect["neg_png_truncated.png"] = [None]
    bad = bytearray(full)
    i = full.index(b"IDAT")
    ln = struct.unpack(">I", full[i - 4:i])[0]
    bad[i + 4 + ln] ^= 0xFF  # first CRC byte
    files["neg_png_badcrc.png"] = bytes(bad)
    expect["neg_png_badcrc.png"] = [None]
    files["neg_png_no_ihdr.png"] = b"\x89PNG\r\n\x1a\n" + chunk(b"IDAT", b"xx") + chunk(b"IEND", b"")
    expect["neg_png_no_ihdr.png"] = []
    files["neg_unknown.bin"] = b"TIROL-NOT-AN-IMAGE" * 4
    expect["neg_unknown.bin"] = []
    files["neg_empty.bin"] = b""
    # HEIC is deferred: an ftyp box alone must trap T0 imageio_heic, not pass as unknown.
    files["heic_ftyp_only.heic"] = struct.pack(">I", 24) + b"ftypheic" + b"\0\0\0\0" + b"mif1heic"
    expect["neg_empty.bin"] = []

    g, desc = gif_anim()
    files["gif_anim.gif"] = g
    expect["gif_anim.gif"] = [gif_composite(desc, i) for i in range(3)]
    second = g.index(b"\x2c", g.index(b"\x2c") + 1)  # frame 1 descriptor
    files["neg_gif_truncated.gif"] = g[:second + 10 + 48 + 20]
    expect["neg_gif_truncated.gif"] = [gif_composite(desc, 0), None]
    gi, grgba = gif_interlaced()
    files["gif_interlaced.gif"] = gi
    expect["gif_interlaced.gif"] = [grgba]

    # TIFF: 2 pages (RGB LE with tags, gray with orientation 3), RGBA unassociated, packbits BE.
    le = True
    rgb = bytes(b for i, b in enumerate(Po) if i % 4 != 3)
    p0 = tiff_basic(16, 12, 3, 2, le, [(271, 2, 6, ascii_("Tirol")), (272, 2, 4, ascii_("Q04")),
                                        (282, 5, 1, rational(300, 1, le)), (283, 5, 1, rational(300, 1, le)), (296, 3, 1, short(2, le)),
                                        (305, 2, 8, ascii_("gen.py")), (306, 2, 20, ascii_("2027:01:01 00:00:00"))])
    G2 = gray_pattern(10, 8)
    p1 = tiff_basic(10, 8, 1, 1, le, [(274, 3, 1, short(3, le))])
    files["tiff_pages.tif"] = tiff_file([(p0, rgb), (p1, G2)], le=le)
    expect["tiff_pages.tif"] = [Po, gray_to_rgba(G2)]
    Pa = pattern(12, 10, True)
    pa = tiff_basic(12, 10, 4, 2, False, [(338, 3, 1, short(2, False))])
    files["tiff_rgba_unassoc.tif"] = tiff_file([(pa, Pa)], le=False)
    expect["tiff_rgba_unassoc.tif"] = [Pa]
    G3 = bytes(((x // 4) * 40) & 255 for y in range(8) for x in range(16))
    pb = tiff_basic(16, 8, 1, 1, False)
    pb = [e if e[0] != 259 else (259, 3, 1, short(32773, False)) for e in pb]
    files["tiff_packbits_gray.tif"] = tiff_file([(pb, packbits(G3))], le=False)
    expect["tiff_packbits_gray.tif"] = [gray_to_rgba(G3)]

    # Truncated TIFF: page 0 complete, page 1's strip points past the end of the file.
    tr = bytearray(files["tiff_pages.tif"])
    off1 = struct.unpack("<I", tr[4:8])[0]
    n0 = struct.unpack("<H", tr[off1:off1 + 2])[0]
    off2 = struct.unpack("<I", tr[off1 + 2 + 12 * n0:off1 + 6 + 12 * n0])[0]
    n1 = struct.unpack("<H", tr[off2:off2 + 2])[0]
    for k in range(n1):
        e = off2 + 2 + 12 * k
        if struct.unpack("<H", tr[e:e + 2])[0] == 273:
            tr[e + 8:e + 12] = struct.pack("<I", len(tr) + 100)
    files["neg_tiff_truncated.tif"] = bytes(tr)
    expect["neg_tiff_truncated.tif"] = [Po, None]

    # BMP
    W, H = 13, 7
    Pb = pattern(W, H, False)
    rows = [b"".join(bytes((Pb[(y * W + x) * 4 + 2], Pb[(y * W + x) * 4 + 1], Pb[(y * W + x) * 4])) for x in range(W)) for y in reversed(range(H))]
    files["bmp_24.bmp"] = bmp_file(W, H, 24, rows_padded(rows))
    expect["bmp_24.bmp"] = [Pb]
    idx = [((x * 3 + y) % 16) for y in range(H) for x in range(W)]
    rows = [pack_bits(idx[y * W:(y + 1) * W], 4) for y in range(H)]  # top-down
    files["bmp_4_topdown.bmp"] = bmp_file(W, H, 4, rows_padded(rows), pal_bytes(PAL16), top_down=True)
    expect["bmp_4_topdown.bmp"] = [b"".join(bytes(PAL16[v]) + b"\xff" for v in idx)]
    rows = [bytes(idx[y * W:(y + 1) * W]) for y in reversed(range(H))]
    files["bmp_8.bmp"] = bmp_file(W, H, 8, rows_padded(rows), pal_bytes(PAL16))
    expect["bmp_8.bmp"] = [b"".join(bytes(PAL16[v]) + b"\xff" for v in idx)]
    files["bmp_rle8.bmp"] = bmp_file(W, H, 8, rle8(idx, W, H), pal_bytes(PAL16), compression=1)
    expect["bmp_rle8.bmp"] = [b"".join(bytes(PAL16[v]) + b"\xff" for v in idx)]
    Pa = pattern(W, H, True)
    rows = [b"".join(bytes((Pa[(y * W + x) * 4 + 2], Pa[(y * W + x) * 4 + 1], Pa[(y * W + x) * 4], Pa[(y * W + x) * 4 + 3])) for x in range(W)) for y in reversed(range(H))]
    files["bmp_32_v5_alpha.bmp"] = bmp_file(W, H, 32, rows_padded(rows), compression=3, header=124,
                                            masks=(0xFF0000, 0xFF00, 0xFF, 0xFF000000))
    expect["bmp_32_v5_alpha.bmp"] = [Pa]
    def c565(p):
        return ((p[0] >> 3) << 11) | ((p[1] >> 2) << 5) | (p[2] >> 3)
    def e565(v):
        r, g, b = v >> 11, (v >> 5) & 63, v & 31
        return bytes(((r * 255 + 15) // 31, (g * 255 + 31) // 63, (b * 255 + 15) // 31, 255))
    vals = [c565(Pb[i * 4:i * 4 + 4]) for i in range(W * H)]
    rows = [b"".join(struct.pack("<H", vals[y * W + x]) for x in range(W)) for y in reversed(range(H))]
    files["bmp_16_565.bmp"] = bmp_file(W, H, 16, rows_padded(rows), compression=3, masks=(0xF800, 0x07E0, 0x001F))
    expect["bmp_16_565.bmp"] = [b"".join(e565(v) for v in vals)]
    files["neg_bmp_truncated.bmp"] = files["bmp_24.bmp"][:80]
    expect["neg_bmp_truncated.bmp"] = [None]

    # ICO: PNG 32x32, 32-bit DIB with alpha 16x16, 4-bit DIB with AND mask 16x16
    P32 = pattern(32, 32, True)
    e0 = png(32, 32, 6, 8, rows_rgba(P32, 32, 32))
    P16a = pattern(16, 16, True)
    rows = [b"".join(bytes((P16a[(y * 16 + x) * 4 + 2], P16a[(y * 16 + x) * 4 + 1], P16a[(y * 16 + x) * 4], P16a[(y * 16 + x) * 4 + 3])) for x in range(16)) for y in reversed(range(16))]
    mask0 = rows_padded([b"\0\0"] * 16)
    h1, b1 = dib(16, 16, 32, rows_padded(rows) + mask0, ico=True)
    e1 = h1 + b1
    idx4 = [((x + y) % 16) for y in range(16) for x in range(16)]
    xr = rows_padded([pack_bits(idx4[y * 16:(y + 1) * 16], 4) for y in reversed(range(16))])
    maskbits = [[1 if (x < 4 or y < 2) else 0 for x in range(16)] for y in range(16)]
    mr = rows_padded([pack_bits(maskbits[y], 1) for y in reversed(range(16))])
    h2, b2 = dib(16, 16, 4, xr + mr, pal_bytes(PAL16), ico=True)
    e2 = h2 + b2
    ents = [(32, 32, 0, 32, e0), (16, 16, 0, 32, e1), (16, 16, 16, 4, e2)]
    off = 6 + 16 * len(ents)
    d, body = b"", b""
    for w, h, nc, bpp, data in ents:
        d += struct.pack("<BBBBHHII", w, h, nc, 0, 1, bpp, len(data), off + len(body))
        body += data
    files["ico_multi.ico"] = struct.pack("<HHH", 0, 1, len(ents)) + d + body
    exp2 = b"".join(bytes(PAL16[idx4[y * 16 + x]]) + (b"\0" if maskbits[y][x] else b"\xff") for y in range(16) for x in range(16))
    expect["ico_multi.ico"] = [P32, P16a, exp2]

    # ICNS: is32 + s8mk (16), ic04 ARGB (16), icp5 PNG (32), ic09 JPEG 2000 (not decoded)
    Pi = pattern(16, 16, True)
    rle = b"".join(icns_rle(p) for p in planes(Pi, (0, 1, 2)))
    argb = b"ARGB" + b"".join(icns_rle(p) for p in planes(Pi, (3, 0, 1, 2)))
    jp2 = b"\0\0\0\x0cjP  \r\n\x87\n" + b"\0" * 32
    body = icns_elem(b"is32", rle) + icns_elem(b"s8mk", bytes(Pi[3::4])) + icns_elem(b"ic04", argb) + \
        icns_elem(b"icp5", png(32, 32, 6, 8, rows_rgba(P32, 32, 32))) + icns_elem(b"ic09", jp2)
    files["icns_mixed.icns"] = b"icns" + struct.pack(">I", len(body) + 8) + body
    expect["icns_mixed.icns"] = [Pi, Pi, P32, None]
    return files, expect


def expected_rgba(name, index):
    return build()[1][name][index]


def main():
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    files, _ = build()
    for name, data in sorted(files.items()):
        with open(os.path.join(out, name), "wb") as f:
            f.write(data)


if __name__ == "__main__":
    main()
