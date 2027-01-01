#!/usr/bin/env python3
"""U12-1 vector generator. Original, Apache-2.0. Standard library only.

Writes into OUT:
  vectors.json   pixel-format vectors (committed copy must match)
  pixels.txt     the same vectors, one per line, for tests/test.c
  zip/NNN.in     zip corpus input
  zip/NNN.z      its zlib (RFC 1950) or raw deflate stream, from Python's zlib
  zip/list.txt   "NNN kind" per stream, kind zlib or raw

Pixel layouts are the hypotheses in pixels.c; expected RGBA is computed
here independently of the C decoder.
"""
import json
import os
import random
import sys
import zlib


def le16(v):
    return bytes((v & 0xFF, v >> 8))


def to8(v16):
    return (v16 * 255 + 32767) // 65535


def pixel(fmt, px):
    """px: (gray, alpha) or (r, g, b, a) in the format's own depth."""
    if fmt == "GA8 ":
        g, a = px
        return bytes((g, a)), (g * 257,) * 3 + (a * 257,)
    if fmt == "GA16":
        g, a = px
        return le16(g) + le16(a), (g, g, g, a)
    r, g, b, a = px
    return le16(r) + le16(g) + le16(b) + le16(a), (r, g, b, a)


def image(fmt, w, h, pad, pixels):
    src, rgba16 = b"", []
    for y in range(h):
        row = b""
        for x in range(w):
            raw, c = pixel(fmt, pixels[y * w + x])
            row += raw
            rgba16 += c
        src += row + bytes(0xEE for _ in range(pad))  # padding must be ignored
    bpr = len(src) // h
    return {
        "format": fmt,
        "width": w,
        "height": h,
        "bytes_per_row": bpr,
        "src": src.hex(),
        "rgba8": bytes(to8(v) for v in rgba16).hex(),
        "rgba16": rgba16,
    }


def pixel_vectors():
    rnd = random.Random(1201)
    v = []
    # Every vector has gray != alpha and red != blue, so a swap is visible.
    v.append(image("GA8 ", 1, 1, 0, [(0x20, 0xFF)]))
    v.append(image("GA8 ", 3, 2, 2, [(0x00, 0x80), (0x7F, 0xFF), (0xFF, 0x01),
                                     (0x12, 0x34), (0x56, 0x78), (0x9A, 0xBC)]))
    v.append(image("GA16", 1, 1, 0, [(0x1234, 0xFFFF)]))
    v.append(image("GA16", 2, 3, 4, [(0x0000, 0x8000), (0xFFFF, 0x0001), (0x8080, 0x7F7F),
                                     (0x00FF, 0xFF00), (0x4000, 0xC000), (0x0101, 0x1010)]))
    v.append(image("RGBW", 1, 1, 0, [(0xFFFF, 0x8000, 0x0000, 0xFFFF)]))
    v.append(image("RGBW", 2, 2, 8, [(0x0000, 0x0000, 0xFFFF, 0xFFFF), (0x1111, 0x2222, 0x3333, 0x4444),
                                     (0xFEDC, 0xBA98, 0x7654, 0x3210), (0x00FF, 0xFF00, 0x0F0F, 0xF0F0)]))
    pts = []
    for _ in range(16):
        while True:
            p = tuple(rnd.randrange(65536) for _ in range(4))
            if p[0] != p[2]:
                break
        pts.append(p)
    v.append(image("RGBW", 4, 4, 0, pts))
    return v


def zip_corpus(rnd):
    words = [b"asset ", b"catalog ", b"rendition ", b"dark ", b"light ", b"\n"]
    inputs = [b"", b"a", bytes(1000), bytes(range(256)) * 40,
              bytes(rnd.randrange(256) for _ in range(5000)),
              b"".join(rnd.choice(words) for _ in range(20000)),
              bytes((i // 4) * (i % 4 + 1) & 0xFF for i in range(70000))]
    out = []
    strategies = [zlib.Z_DEFAULT_STRATEGY, zlib.Z_FILTERED, zlib.Z_HUFFMAN_ONLY, zlib.Z_RLE, zlib.Z_FIXED]
    for data in inputs:
        for level in (0, 1, 6, 9):
            for strat in strategies:
                for wbits, kind in ((15, "zlib"), (-15, "raw")):
                    c = zlib.compressobj(level, zlib.DEFLATED, wbits, 9, strat)
                    out.append((kind, data, c.compress(data) + c.flush()))
    return out


def main():
    if len(sys.argv) != 2:
        sys.exit("usage: mkvectors.py OUTDIR")
    outdir = sys.argv[1]
    os.makedirs(os.path.join(outdir, "zip"), exist_ok=True)
    vec = {"v": 0, "ticket": "U12-1",
           "note": "Original pixel vectors. Layouts are hypotheses pending U12-2 captures.",
           "pixels": pixel_vectors()}
    with open(os.path.join(outdir, "vectors.json"), "w") as f:
        json.dump(vec, f, indent=1, sort_keys=True)
        f.write("\n")
    with open(os.path.join(outdir, "pixels.txt"), "w") as f:
        for p in vec["pixels"]:
            f.write("%s %d %d %d %s %s %s\n" % (p["format"].replace(" ", "_"), p["width"], p["height"],
                                                p["bytes_per_row"], p["src"], p["rgba8"],
                                                "".join("%04x" % c for c in p["rgba16"])))
    rnd = random.Random(1202)
    with open(os.path.join(outdir, "zip", "list.txt"), "w") as lst:
        for i, (kind, data, comp) in enumerate(zip_corpus(rnd)):
            open(os.path.join(outdir, "zip", "%03d.in" % i), "wb").write(data)
            open(os.path.join(outdir, "zip", "%03d.z" % i), "wb").write(comp)
            lst.write("%03d %s\n" % (i, kind))


if __name__ == "__main__":
    main()
