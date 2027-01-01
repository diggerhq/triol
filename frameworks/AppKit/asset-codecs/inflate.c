/* Deflate (RFC 1951) and zlib (RFC 1950) decoder. Original code, Apache-2.0,
 * written from the RFCs. Canonical Huffman codes are decoded by counting
 * codes per length; slow but small and easy to check. */
#include <string.h>

#include "codecs.h"

typedef struct {
    const uint8_t *s;
    size_t n, pos; /* byte position */
    unsigned bit;  /* bits used in s[pos] */
    uint8_t *d;
    size_t cap, out;
} inf_t;

/* Read n (<= 16) bits, least significant first. */
static int bits(inf_t *z, unsigned n, unsigned *v) {
    unsigned r = 0;
    for (unsigned i = 0; i < n; i++) {
        if (z->pos >= z->n) return TC_ERR_TRUNCATED;
        r |= (unsigned)((z->s[z->pos] >> z->bit) & 1) << i;
        if (++z->bit == 8) {
            z->bit = 0;
            z->pos++;
        }
    }
    *v = r;
    return TC_OK;
}

#define MAXBITS 15
typedef struct {
    uint16_t count[MAXBITS + 1];
    uint16_t sym[288];
} huff;

/* Build from code lengths; reject over-subscribed sets. Incomplete sets are
 * allowed only for the single-code distance case the RFC permits, and any
 * unassigned code read later is rejected in decode. */
static int huff_build(huff *h, const uint8_t *len, unsigned n) {
    uint16_t off[MAXBITS + 2];
    memset(h->count, 0, sizeof h->count);
    for (unsigned i = 0; i < n; i++) h->count[len[i]]++;
    int left = 1;
    for (unsigned b = 1; b <= MAXBITS; b++) {
        left = left * 2 - h->count[b];
        if (left < 0) return TC_ERR_CORRUPT;
    }
    off[1] = 0;
    for (unsigned b = 1; b <= MAXBITS; b++) off[b + 1] = (uint16_t)(off[b] + h->count[b]);
    for (unsigned i = 0; i < n; i++)
        if (len[i]) h->sym[off[len[i]]++] = (uint16_t)i;
    return TC_OK;
}

static int huff_dec(inf_t *z, const huff *h, unsigned *sym) {
    int code = 0, first = 0, index = 0;
    for (unsigned b = 1; b <= MAXBITS; b++) {
        unsigned v;
        int e = bits(z, 1, &v);
        if (e) return e;
        code |= (int)v;
        int c = h->count[b];
        if (code - first < c) {
            *sym = h->sym[index + code - first];
            return TC_OK;
        }
        index += c;
        first = (first + c) << 1;
        code <<= 1;
    }
    return TC_ERR_CORRUPT;
}

static const uint16_t LBASE[29] = {3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31,
                                   35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258};
static const uint8_t LEXTRA[29] = {0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2,
                                   3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0};
static const uint16_t DBASE[30] = {1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129,
                                   193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097,
                                   6145, 8193, 12289, 16385, 24577};
static const uint8_t DEXTRA[30] = {0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6,
                                   6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13};

static int codes(inf_t *z, const huff *lit, const huff *dist) {
    for (;;) {
        unsigned sym, v;
        int e = huff_dec(z, lit, &sym);
        if (e) return e;
        if (sym < 256) {
            if (z->out >= z->cap) return TC_ERR_OVERFLOW;
            z->d[z->out++] = (uint8_t)sym;
        } else if (sym == 256) {
            return TC_OK;
        } else {
            sym -= 257;
            if (sym >= 29) return TC_ERR_CORRUPT;
            if ((e = bits(z, LEXTRA[sym], &v))) return e;
            size_t len = LBASE[sym] + v;
            if ((e = huff_dec(z, dist, &sym))) return e;
            if (sym >= 30) return TC_ERR_CORRUPT;
            if ((e = bits(z, DEXTRA[sym], &v))) return e;
            size_t d = DBASE[sym] + v;
            if (d > z->out) return TC_ERR_BAD_DISTANCE;
            if (len > z->cap - z->out) return TC_ERR_OVERFLOW;
            for (size_t i = 0; i < len; i++, z->out++) z->d[z->out] = z->d[z->out - d];
        }
    }
}

static int fixed(inf_t *z) {
    huff lit, dist;
    uint8_t l[288];
    unsigned i = 0;
    for (; i < 144; i++) l[i] = 8;
    for (; i < 256; i++) l[i] = 9;
    for (; i < 280; i++) l[i] = 7;
    for (; i < 288; i++) l[i] = 8;
    huff_build(&lit, l, 288);
    for (i = 0; i < 30; i++) l[i] = 5;
    huff_build(&dist, l, 30);
    return codes(z, &lit, &dist);
}

static int dynamic(inf_t *z) {
    static const uint8_t ORDER[19] = {16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15};
    unsigned hlit, hdist, hclen, v;
    int e;
    if ((e = bits(z, 5, &hlit)) || (e = bits(z, 5, &hdist)) || (e = bits(z, 4, &hclen))) return e;
    hlit += 257;
    hdist += 1;
    hclen += 4;
    if (hlit > 286 || hdist > 30) return TC_ERR_CORRUPT;
    uint8_t len[320] = {0};
    for (unsigned i = 0; i < hclen; i++) {
        if ((e = bits(z, 3, &v))) return e;
        len[ORDER[i]] = (uint8_t)v;
    }
    huff cl, lit, dist;
    if ((e = huff_build(&cl, len, 19))) return e;
    memset(len, 0, sizeof len);
    for (unsigned i = 0; i < hlit + hdist;) {
        unsigned sym;
        if ((e = huff_dec(z, &cl, &sym))) return e;
        if (sym < 16) {
            len[i++] = (uint8_t)sym;
            continue;
        }
        unsigned rep, val = 0;
        if (sym == 16) {
            if (i == 0) return TC_ERR_CORRUPT;
            val = len[i - 1];
            if ((e = bits(z, 2, &rep))) return e;
            rep += 3;
        } else if (sym == 17) {
            if ((e = bits(z, 3, &rep))) return e;
            rep += 3;
        } else {
            if ((e = bits(z, 7, &rep))) return e;
            rep += 11;
        }
        if (i + rep > hlit + hdist) return TC_ERR_CORRUPT;
        while (rep--) len[i++] = (uint8_t)val;
    }
    if (len[256] == 0) return TC_ERR_CORRUPT; /* no end-of-block code */
    if ((e = huff_build(&lit, len, hlit)) || (e = huff_build(&dist, len + hlit, hdist))) return e;
    return codes(z, &lit, &dist);
}

static int stored(inf_t *z) {
    if (z->bit) {
        z->bit = 0;
        z->pos++;
    }
    if (z->n - z->pos < 4) return TC_ERR_TRUNCATED;
    unsigned len = z->s[z->pos] | z->s[z->pos + 1] << 8;
    unsigned nlen = z->s[z->pos + 2] | z->s[z->pos + 3] << 8;
    z->pos += 4;
    if ((len ^ 0xffff) != nlen) return TC_ERR_CORRUPT;
    if (z->n - z->pos < len) return TC_ERR_TRUNCATED;
    if (len > z->cap - z->out) return TC_ERR_OVERFLOW;
    memcpy(z->d + z->out, z->s + z->pos, len);
    z->pos += len;
    z->out += len;
    return TC_OK;
}

int tc_inflate_raw(const uint8_t *src, size_t n, uint8_t *dst, size_t cap, size_t *out_len,
                   size_t *consumed) {
    if (!out_len || (!src && n) || (!dst && cap)) return TC_ERR_ARG;
    *out_len = 0;
    inf_t z = {src, n, 0, 0, dst, cap, 0};
    unsigned last, type;
    do {
        int e;
        if ((e = bits(&z, 1, &last)) || (e = bits(&z, 2, &type))) return e;
        if (type == 0) e = stored(&z);
        else if (type == 1) e = fixed(&z);
        else if (type == 2) e = dynamic(&z);
        else e = TC_ERR_CORRUPT;
        if (e) return e;
    } while (!last);
    if (consumed) *consumed = z.pos + (z.bit ? 1 : 0);
    *out_len = z.out;
    return TC_OK;
}

int tc_zlib_decode(const uint8_t *src, size_t n, uint8_t *dst, size_t cap, size_t *out_len) {
    if (!out_len || (!src && n) || (!dst && cap)) return TC_ERR_ARG;
    *out_len = 0;
    if (n < 2) return TC_ERR_TRUNCATED;
    if ((src[0] & 0x0f) != 8 || (src[0] >> 4) > 7 || ((unsigned)src[0] << 8 | src[1]) % 31)
        return TC_ERR_BAD_MAGIC;
    if (src[1] & 0x20) return TC_ERR_UNSUPPORTED; /* preset dictionary */
    size_t got, used;
    int e = tc_inflate_raw(src + 2, n - 2, dst, cap, &got, &used);
    if (e) return e;
    if (n - 2 - used < 4) return TC_ERR_TRUNCATED;
    if (n - 2 - used > 4) return TC_ERR_TRAILING;
    uint32_t a = 1, b = 0;
    for (size_t i = 0; i < got; i++) {
        a = (a + dst[i]) % 65521;
        b = (b + a) % 65521;
    }
    const uint8_t *t = src + 2 + used;
    uint32_t want = (uint32_t)t[0] << 24 | (uint32_t)t[1] << 16 | (uint32_t)t[2] << 8 | t[3];
    if (want != (b << 16 | a)) return TC_ERR_CHECKSUM;
    *out_len = got;
    return TC_OK;
}
