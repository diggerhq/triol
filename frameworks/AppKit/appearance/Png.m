// Tirol AppKit U10: PNG decoding for NSImage. Original code written from
// RFC 1950/1951 (zlib, DEFLATE) and the PNG specification (W3C, 2nd ed.).
// Malformed input returns nil; valid files using a feature outside this
// slice (16-bit samples, Adam7 interlace) trap as unsupported.
#import "Appearance.h"
#include <stdlib.h>
#include <string.h>

enum { kMaxPixels = 16384 * 16384 / 4, kMaxOut = 1 << 28 };

// ---- DEFLATE (RFC 1951) --------------------------------------------------

typedef struct {
    const unsigned char *in;
    size_t n, pos;
    unsigned bit, nbits;
    unsigned char *out;
    size_t len, cap, limit;
    int bad;
} Inflater;

static unsigned bits(Inflater *z, unsigned need) {
    while (z->nbits < need) {
        if (z->pos >= z->n) {
            z->bad = 1;
            return 0;
        }
        z->bit |= (unsigned)z->in[z->pos++] << z->nbits;
        z->nbits += 8;
    }
    unsigned v = z->bit & ((1u << need) - 1);
    z->bit >>= need;
    z->nbits -= need;
    return v;
}

static int emit(Inflater *z, unsigned char c) {
    if (z->len >= z->limit) return z->bad = 1, 0;
    if (z->len == z->cap) {
        size_t nc = z->cap ? z->cap * 2 : 4096;
        if (nc > z->limit) nc = z->limit;
        unsigned char *p = realloc(z->out, nc);
        if (!p) return z->bad = 1, 0;
        z->out = p;
        z->cap = nc;
    }
    z->out[z->len++] = c;
    return 1;
}

typedef struct {
    unsigned short count[16];
    unsigned short symbol[320];
} Huffman;

// Canonical code from lengths. Returns 0 on an over-subscribed set.
static int build(Huffman *h, const unsigned char *lengths, unsigned n) {
    unsigned short offs[16];
    memset(h->count, 0, sizeof h->count);
    for (unsigned i = 0; i < n; i++) h->count[lengths[i]]++;
    h->count[0] = 0;
    int left = 1;
    for (int len = 1; len < 16; len++) {
        left <<= 1;
        left -= h->count[len];
        if (left < 0) return 0;
    }
    offs[1] = 0;
    for (int len = 1; len < 15; len++) offs[len + 1] = offs[len] + h->count[len];
    for (unsigned i = 0; i < n; i++)
        if (lengths[i]) h->symbol[offs[lengths[i]]++] = (unsigned short)i;
    return 1;
}

static int decode(Inflater *z, const Huffman *h) {
    int code = 0, first = 0, index = 0;
    for (int len = 1; len < 16; len++) {
        code |= (int)bits(z, 1);
        if (z->bad) return -1;
        int count = h->count[len];
        if (code - count < first) return h->symbol[index + (code - first)];
        index += count;
        first += count;
        first <<= 1;
        code <<= 1;
    }
    z->bad = 1;
    return -1;
}

static const unsigned short lenBase[] = {3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27,
                                         31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258};
static const unsigned char lenExtra[] = {0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2,
                                         2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0};
static const unsigned short distBase[] = {1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129,
                                          193, 257, 385, 513, 769, 1025, 1537, 2049, 3073,
                                          4097, 6145, 8193, 12289, 16385, 24577};
static const unsigned char distExtra[] = {0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6,
                                          6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13};

static int codes(Inflater *z, const Huffman *lit, const Huffman *dist) {
    for (;;) {
        int sym = decode(z, lit);
        if (sym < 0) return 0;
        if (sym < 256) {
            if (!emit(z, (unsigned char)sym)) return 0;
        } else if (sym == 256) {
            return 1;
        } else {
            sym -= 257;
            if (sym >= 29) return z->bad = 1, 0;
            unsigned len = lenBase[sym] + bits(z, lenExtra[sym]);
            int d = decode(z, dist);
            if (d < 0 || d >= 30) return z->bad = 1, 0;
            size_t back = distBase[d] + bits(z, distExtra[d]);
            if (z->bad || back > z->len) return z->bad = 1, 0;
            while (len--)
                if (!emit(z, z->out[z->len - back])) return 0;
        }
    }
}

static int inflateBlocks(Inflater *z) {
    int last;
    do {
        last = (int)bits(z, 1);
        unsigned type = bits(z, 2);
        if (z->bad) return 0;
        if (type == 0) {
            z->bit = 0;
            z->nbits = 0;
            if (z->pos + 4 > z->n) return 0;
            unsigned len = z->in[z->pos] | z->in[z->pos + 1] << 8;
            unsigned nlen = z->in[z->pos + 2] | z->in[z->pos + 3] << 8;
            z->pos += 4;
            if ((len ^ 0xffff) != nlen || len > z->n - z->pos) return 0;
            for (unsigned i = 0; i < len; i++)
                if (!emit(z, z->in[z->pos++])) return 0;
        } else if (type == 1 || type == 2) {
            Huffman lit, dist;
            unsigned char lengths[320];
            if (type == 1) {
                unsigned i = 0;
                for (; i < 144; i++) lengths[i] = 8;
                for (; i < 256; i++) lengths[i] = 9;
                for (; i < 280; i++) lengths[i] = 7;
                for (; i < 288; i++) lengths[i] = 8;
                build(&lit, lengths, 288);
                for (i = 0; i < 30; i++) lengths[i] = 5;
                build(&dist, lengths, 30);
            } else {
                static const unsigned char order[19] = {16, 17, 18, 0, 8, 7, 9, 6, 10, 5,
                                                        11, 4, 12, 3, 13, 2, 14, 1, 15};
                unsigned nlen = bits(z, 5) + 257, ndist = bits(z, 5) + 1, ncode = bits(z, 4) + 4;
                if (z->bad || nlen > 286 || ndist > 30) return 0;
                memset(lengths, 0, 19);
                for (unsigned i = 0; i < ncode; i++) lengths[order[i]] = (unsigned char)bits(z, 3);
                Huffman lencode;
                if (z->bad || !build(&lencode, lengths, 19)) return 0;
                unsigned i = 0;
                while (i < nlen + ndist) {
                    int sym = decode(z, &lencode);
                    if (sym < 0) return 0;
                    if (sym < 16) {
                        lengths[i++] = (unsigned char)sym;
                        continue;
                    }
                    unsigned char v = 0;
                    unsigned rep;
                    if (sym == 16) {
                        if (i == 0) return 0;
                        v = lengths[i - 1];
                        rep = 3 + bits(z, 2);
                    } else if (sym == 17) {
                        rep = 3 + bits(z, 3);
                    } else {
                        rep = 11 + bits(z, 7);
                    }
                    if (z->bad || i + rep > nlen + ndist) return 0;
                    while (rep--) lengths[i++] = v;
                }
                if (lengths[256] == 0) return 0;
                if (!build(&lit, lengths, nlen) || !build(&dist, lengths + nlen, ndist)) return 0;
            }
            if (!codes(z, &lit, &dist)) return 0;
        } else {
            return 0;
        }
    } while (!last);
    return !z->bad;
}

// zlib stream (RFC 1950) with Adler-32 check.
static unsigned char *zlibInflate(const unsigned char *in, size_t n, size_t expect, size_t *outLen) {
    if (n < 6 || (in[0] & 0x0f) != 8 || (in[0] >> 4) > 7 || ((in[0] << 8) | in[1]) % 31 || (in[1] & 0x20))
        return NULL;
    Inflater z = {in + 2, n - 6, 0, 0, 0, NULL, 0, 0, expect, 0};
    if (!inflateBlocks(&z) || z.len != expect) {
        free(z.out);
        return NULL;
    }
    unsigned long a = 1, b = 0;
    for (size_t i = 0; i < z.len; i++) {
        a = (a + z.out[i]) % 65521;
        b = (b + a) % 65521;
    }
    const unsigned char *t = in + n - 4;
    unsigned long want = (unsigned long)t[0] << 24 | t[1] << 16 | t[2] << 8 | t[3];
    if (((b << 16) | a) != want) {
        free(z.out);
        return NULL;
    }
    *outLen = z.len;
    return z.out;
}

// ---- PNG -----------------------------------------------------------------

static unsigned long be32(const unsigned char *p) {
    return (unsigned long)p[0] << 24 | (unsigned long)p[1] << 16 | (unsigned long)p[2] << 8 | p[3];
}

static unsigned long crc32(const unsigned char *p, size_t n) {
    unsigned long c = 0xffffffffUL;
    for (size_t i = 0; i < n; i++) {
        c ^= p[i];
        for (int k = 0; k < 8; k++) c = (c >> 1) ^ (0xedb88320UL & (0UL - (c & 1)));
    }
    return c ^ 0xffffffffUL;
}

static int paeth(int a, int b, int c) {
    int p = a + b - c, pa = abs(p - a), pb = abs(p - b), pc = abs(p - c);
    return pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
}

NSBitmapImageRep *U10DecodePNG(const unsigned char *d, size_t n) {
    static const unsigned char sig[8] = {0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n'};
    if (n < 8 || memcmp(d, sig, 8) != 0) return nil;
    size_t pos = 8;
    unsigned long w = 0, h = 0;
    int depth = 0, type = -1, interlace = 0, sawHeader = 0, sawEnd = 0;
    unsigned char palette[256][4];
    unsigned npal = 0;
    int trnsGray = -1, trnsRGB[3] = {-1, -1, -1};
    unsigned char *idat = NULL;
    size_t idatLen = 0;
    NSBitmapImageRep *rep = nil;
    unsigned char *raw = NULL;

    while (pos + 12 <= n && !sawEnd) {
        unsigned long len = be32(d + pos);
        if (len > n - pos - 12) goto fail;
        const unsigned char *type4 = d + pos + 4, *body = d + pos + 8;
        if (crc32(type4, len + 4) != be32(body + len)) goto fail;
        if (!sawHeader && memcmp(type4, "IHDR", 4) != 0) goto fail;
        if (memcmp(type4, "IHDR", 4) == 0) {
            if (len != 13 || sawHeader) goto fail;
            sawHeader = 1;
            w = be32(body);
            h = be32(body + 4);
            depth = body[8];
            type = body[9];
            interlace = body[12];
            if (!w || !h || w > 16384 || h > 16384 || w * h > kMaxPixels || body[10] || body[11] ||
                interlace > 1)
                goto fail;
            int ok = (type == 0 && (depth == 1 || depth == 2 || depth == 4 || depth == 8 || depth == 16)) ||
                     (type == 3 && (depth == 1 || depth == 2 || depth == 4 || depth == 8)) ||
                     ((type == 2 || type == 4 || type == 6) && (depth == 8 || depth == 16));
            if (!ok) goto fail;
        } else if (memcmp(type4, "PLTE", 4) == 0) {
            if (len % 3 || len / 3 > 256 || len == 0) goto fail;
            npal = (unsigned)(len / 3);
            for (unsigned i = 0; i < npal; i++) {
                memcpy(palette[i], body + 3 * i, 3);
                palette[i][3] = 255;
            }
        } else if (memcmp(type4, "tRNS", 4) == 0) {
            if (type == 3) {
                if (len > npal) goto fail;
                for (unsigned i = 0; i < len; i++) palette[i][3] = body[i];
            } else if (type == 0 && len == 2) {
                trnsGray = body[0] << 8 | body[1];
            } else if (type == 2 && len == 6) {
                for (int k = 0; k < 3; k++) trnsRGB[k] = body[2 * k] << 8 | body[2 * k + 1];
            }
        } else if (memcmp(type4, "IDAT", 4) == 0) {
            unsigned char *p = realloc(idat, idatLen + len + 1);
            if (!p) goto fail;
            idat = p;
            memcpy(idat + idatLen, body, len);
            idatLen += len;
        } else if (memcmp(type4, "IEND", 4) == 0) {
            sawEnd = 1;
        } else if (!(type4[0] & 0x20)) {
            goto fail; // unknown critical chunk
        }
        pos += len + 12;
    }
    if (!sawHeader || !sawEnd || !idat || (type == 3 && !npal)) goto fail;
    if (interlace) U10Unsupported("png_interlaced");
    if (depth == 16) U10Unsupported("png_depth16");

    int channels = type == 2 ? 3 : type == 4 ? 2 : type == 6 ? 4 : 1;
    size_t bpp = (size_t)(channels * depth + 7) / 8;
    size_t stride = (w * (size_t)channels * depth + 7) / 8;
    size_t rawLen;
    raw = zlibInflate(idat, idatLen, (stride + 1) * h, &rawLen);
    if (!raw) goto fail;

    // Unfilter in place; row y starts at raw + y*(stride+1) + 1.
    for (unsigned long y = 0; y < h; y++) {
        unsigned char *row = raw + y * (stride + 1);
        unsigned char f = row[0];
        unsigned char *cur = row + 1, *prev = y ? row - stride : NULL;
        if (f > 4) goto fail;
        for (size_t i = 0; i < stride; i++) {
            int a = i >= bpp ? cur[i - bpp] : 0, b = prev ? prev[i] : 0;
            int c = prev && i >= bpp ? prev[i - bpp] : 0;
            int add = f == 1 ? a : f == 2 ? b : f == 3 ? (a + b) / 2 : f == 4 ? paeth(a, b, c) : 0;
            cur[i] = (unsigned char)(cur[i] + add);
        }
    }

    rep = [[NSBitmapImageRep alloc] initWithPixelsWide:(NSInteger)w pixelsHigh:(NSInteger)h];
    unsigned char *out = [rep bitmapData];
    for (unsigned long y = 0; y < h; y++) {
        const unsigned char *s = raw + y * (stride + 1) + 1;
        for (unsigned long x = 0; x < w; x++) {
            unsigned char *p = out + (y * w + x) * 4;
            if (depth < 8) {
                unsigned per = 8 / depth, shift = 8 - depth * (1 + x % per);
                unsigned v = (s[x / per] >> shift) & ((1u << depth) - 1);
                if (type == 3) {
                    if (v >= npal) goto fail;
                    memcpy(p, palette[v], 4);
                } else {
                    unsigned g = v * 255 / ((1u << depth) - 1);
                    p[0] = p[1] = p[2] = (unsigned char)g;
                    p[3] = (int)v == trnsGray ? 0 : 255;
                }
                continue;
            }
            const unsigned char *q = s + x * channels;
            switch (type) {
            case 0:
                p[0] = p[1] = p[2] = q[0];
                p[3] = q[0] == trnsGray ? 0 : 255;
                break;
            case 2:
                memcpy(p, q, 3);
                p[3] = (q[0] == trnsRGB[0] && q[1] == trnsRGB[1] && q[2] == trnsRGB[2]) ? 0 : 255;
                break;
            case 3:
                if (q[0] >= npal) goto fail;
                memcpy(p, palette[q[0]], 4);
                break;
            case 4:
                p[0] = p[1] = p[2] = q[0];
                p[3] = q[1];
                break;
            default:
                memcpy(p, q, 4);
            }
        }
    }
    free(raw);
    free(idat);
    return rep;
fail:
    free(raw);
    free(idat);
    if (rep) [rep release];
    return nil;
}
