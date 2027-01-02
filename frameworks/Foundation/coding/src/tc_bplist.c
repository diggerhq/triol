/*
 * Binary property list "bplist00" reader and writer. Original code.
 *
 * Writer layout follows the public format description and CF's algorithm
 * (read as data in swift-corelibs-foundation CFBinaryPList.c, Apache-2.0):
 *   - objects are flattened depth-first, pre-order; a dictionary adds itself,
 *     then all its keys, then all its values;
 *   - strings, numbers, dates and data are merged when equal (policy); bools,
 *     arrays, dictionaries and UIDs are never merged, but a pointer seen a
 *     second time still gets a (dead) object slot while references resolve to
 *     the first slot, exactly as CF's objtable does;
 *   - the top object is always object 0;
 *   - object reference size = byte count of the object count; offset size =
 *     byte count of the offset-table start (1, 2, 4 or 8 bytes);
 *   - integers: unsigned value <= 0xff / 0xffff / 0xffffffff in 1/2/4 bytes,
 *     anything else (including every negative) in 8; 128-bit CFNumbers in 16;
 *   - reals: float32 numbers in 4 bytes, others in 8;
 *   - strings: ASCII in 0x5_, otherwise UTF-16BE in 0x6_ (count in units).
 */
#include "tc_internal.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

/* ---------- writer ---------- */

typedef struct {
    const tc_value **objs;   /* flattened object list */
    size_t n, cap;
    /* pointer -> refnum (first slot wins) */
    const tc_value **pkeys;
    uint32_t *pvals;
    size_t pcap, pn;
    /* uniquing set: indices into objs of uniqued representatives */
    uint32_t *uslots; /* 0 = empty, else refnum + 1 */
    size_t ucap, un;
    tc_unique_policy pol;
    int oom;
} flat;

static uint64_t mix64(uint64_t x) {
    x ^= x >> 33;
    x *= 0xff51afd7ed558ccdULL;
    x ^= x >> 33;
    x *= 0xc4ceb9fe1a85ec53ULL;
    x ^= x >> 33;
    return x;
}

static uint64_t ptr_hash(const void *p) { return mix64((uint64_t)(uintptr_t)p); }

static uint64_t val_hash(const tc_value *v, tc_unique_policy pol) {
    uint64_t h = 1469598103934665603ULL;
    switch (v->type) {
    case TC_STRING:
        for (size_t i = 0; i < v->u.str.n; i++) h = (h ^ v->u.str.u[i]) * 1099511628211ULL;
        return mix64(h ^ 1);
    case TC_DATA:
        for (size_t i = 0; i < v->u.data.n; i++) h = (h ^ v->u.data.p[i]) * 1099511628211ULL;
        return mix64(h ^ 2);
    case TC_DATE: {
        double d = v->u.date == 0 ? 0 : v->u.date;
        uint64_t b;
        memcpy(&b, &d, 8);
        return mix64(b ^ 3);
    }
    case TC_INT:
    case TC_REAL: {
        uint64_t tag = pol == TC_UNIQUE_TYPED ? (uint64_t)v->type * 7 + (uint64_t)(v->type == TC_REAL && v->u.r.is32) : 0;
        if (v->type == TC_INT && !v->u.i.is128) return mix64(v->u.i.lo ^ tag);
        if (v->type == TC_INT) return mix64(v->u.i.lo ^ (uint64_t)v->u.i.hi ^ tag ^ 5);
        double d = v->u.r.d;
        if (isnan(d)) return mix64(0x7ff8ULL ^ tag);
        if (d == floor(d) && d >= -9223372036854775808.0 && d < 9223372036854775808.0)
            return mix64((uint64_t)(int64_t)d ^ tag);
        if (d == floor(d) && d >= 0 && d < 18446744073709551616.0) /* 128-bit ints up to 2^64 */
            return mix64((uint64_t)d ^ tag ^ 5);
        uint64_t b;
        memcpy(&b, &d, 8);
        return mix64(b ^ tag ^ 4);
    }
    default: return 0;
    }
}

static int val_eq(const tc_value *a, const tc_value *b, tc_unique_policy pol) {
    int an = a->type == TC_INT || a->type == TC_REAL, bn = b->type == TC_INT || b->type == TC_REAL;
    if (an && bn) {
        if (pol == TC_UNIQUE_TYPED) {
            if (a->type != b->type) return 0;
            if (a->type == TC_REAL) {
                if (a->u.r.is32 != b->u.r.is32) return 0;
                if (isnan(a->u.r.d) && isnan(b->u.r.d)) return 1;
                uint64_t x, y; /* typed: keep 0.0 and -0.0 apart */
                memcpy(&x, &a->u.r.d, 8);
                memcpy(&y, &b->u.r.d, 8);
                return x == y;
            }
        }
        return tc_number_equal(a, b);
    }
    return a->type == b->type && tc_equal(a, b);
}

static int grow_tables(flat *f);

static uint32_t ptr_get(flat *f, const tc_value *p, int *found) {
    size_t m = f->pcap - 1, i = ptr_hash(p) & m;
    while (f->pkeys[i]) {
        if (f->pkeys[i] == p) {
            *found = 1;
            return f->pvals[i];
        }
        i = (i + 1) & m;
    }
    *found = 0;
    return 0;
}

static void ptr_add(flat *f, const tc_value *p, uint32_t ref) {
    size_t m = f->pcap - 1, i = ptr_hash(p) & m;
    while (f->pkeys[i]) {
        if (f->pkeys[i] == p) return; /* CFDictionaryAddValue keeps the first */
        i = (i + 1) & m;
    }
    f->pkeys[i] = p;
    f->pvals[i] = ref;
    f->pn++;
}

/* Returns refnum+1 of an equal representative, or 0 and inserts `ref`. */
static uint32_t uniq_find_or_add(flat *f, const tc_value *v, uint32_t ref) {
    size_t m = f->ucap - 1, i = val_hash(v, f->pol) & m;
    while (f->uslots[i]) {
        const tc_value *o = f->objs[f->uslots[i] - 1];
        if (val_eq(o, v, f->pol)) return f->uslots[i];
        i = (i + 1) & m;
    }
    f->uslots[i] = ref + 1;
    f->un++;
    return 0;
}

static int grow_tables(flat *f) {
    if (f->pn * 2 + 2 >= f->pcap) {
        size_t ncap = f->pcap ? f->pcap * 2 : 64;
        const tc_value **ok = f->pkeys;
        uint32_t *ov = f->pvals;
        size_t ocap = f->pcap;
        f->pkeys = calloc(ncap, sizeof *f->pkeys);
        f->pvals = calloc(ncap, sizeof *f->pvals);
        if (!f->pkeys || !f->pvals) return TC_ERR_NOMEM;
        f->pcap = ncap;
        f->pn = 0;
        for (size_t i = 0; i < ocap; i++)
            if (ok[i]) ptr_add(f, ok[i], ov[i]);
        free(ok);
        free(ov);
    }
    if (f->un * 2 + 2 >= f->ucap) {
        size_t ncap = f->ucap ? f->ucap * 2 : 64;
        uint32_t *os = f->uslots;
        size_t ocap = f->ucap;
        f->uslots = calloc(ncap, sizeof *f->uslots);
        if (!f->uslots) return TC_ERR_NOMEM;
        f->ucap = ncap;
        f->un = 0;
        for (size_t i = 0; i < ocap; i++)
            if (os[i]) (void)uniq_find_or_add(f, f->objs[os[i] - 1], os[i] - 1);
        free(os);
    }
    if (f->n == f->cap) {
        size_t ncap = f->cap ? f->cap * 2 : 64;
        const tc_value **no = realloc(f->objs, ncap * sizeof *no);
        if (!no) return TC_ERR_NOMEM;
        f->objs = no;
        f->cap = ncap;
    }
    return 0;
}

static int flatten(flat *f, const tc_value *v, int depth, tc_error *err) {
    if (depth > TC_MAX_DEPTH) {
        tc_seterr(err, TC_ERR_PLIST_WRITE_INVALID, "property list nested too deeply");
        return TC_ERR_PLIST_WRITE_INVALID;
    }
    if (grow_tables(f)) return TC_ERR_NOMEM;
    if (f->n >= UINT32_MAX) {
        tc_seterr(err, TC_ERR_PLIST_WRITE_INVALID, "too many objects");
        return TC_ERR_PLIST_WRITE_INVALID;
    }
    uint32_t ref = (uint32_t)f->n;
    switch (v->type) {
    case TC_STRING: case TC_INT: case TC_REAL: case TC_DATE: case TC_DATA: {
        int found;
        (void)ptr_get(f, v, &found);
        if (found) return 0; /* same pointer: already in the set */
        if (f->pol != TC_UNIQUE_IDENTITY) {
            /* tentatively place v at `ref` so the set can refer to it */
            f->objs[f->n] = v;
            uint32_t rep = uniq_find_or_add(f, v, ref);
            if (rep) {
                ptr_add(f, v, rep - 1);
                return 0;
            }
        }
        break;
    }
    case TC_NULL:
        tc_seterr(err, TC_ERR_PLIST_WRITE_INVALID, "NSNull is not a property list type");
        return TC_ERR_PLIST_WRITE_INVALID;
    default: break;
    }
    f->objs[f->n++] = v;
    ptr_add(f, v, ref);
    if (v->type == TC_DICT) {
        for (size_t i = 0; i < v->u.dict.n; i++) {
            if (v->u.dict.keys[i]->type != TC_STRING) {
                tc_seterr(err, TC_ERR_PLIST_WRITE_INVALID, "dictionary key is not a string");
                return TC_ERR_PLIST_WRITE_INVALID;
            }
            int r = flatten(f, v->u.dict.keys[i], depth + 1, err);
            if (r) return r;
        }
        for (size_t i = 0; i < v->u.dict.n; i++) {
            int r = flatten(f, v->u.dict.vals[i], depth + 1, err);
            if (r) return r;
        }
    } else if (v->type == TC_ARRAY) {
        for (size_t i = 0; i < v->u.arr.n; i++) {
            int r = flatten(f, v->u.arr.items[i], depth + 1, err);
            if (r) return r;
        }
    }
    return 0;
}

static uint8_t byte_count(uint64_t count) {
    uint8_t size = 0;
    uint64_t mask = ~(uint64_t)0;
    while (count & mask) {
        size++;
        mask <<= 8;
    }
    while (size != 1 && size != 2 && size != 4 && size != 8 && size <= 8) size++;
    return size;
}

static int put_be(tc_buf *b, uint64_t v, unsigned nbytes) {
    uint8_t t[8];
    for (unsigned i = 0; i < nbytes; i++) t[i] = (uint8_t)(v >> (8 * (nbytes - 1 - i)));
    return tc_buf_put(b, t, nbytes);
}

static int put_int_obj(tc_buf *b, uint64_t v) {
    unsigned n, code;
    if (v <= 0xff) { n = 1; code = 0; }
    else if (v <= 0xffff) { n = 2; code = 1; }
    else if (v <= 0xffffffffULL) { n = 4; code = 2; }
    else { n = 8; code = 3; }
    if (tc_buf_putc(b, (uint8_t)(0x10 | code))) return TC_ERR_NOMEM;
    return put_be(b, v, n);
}

static int put_marker_count(tc_buf *b, uint8_t hi, uint64_t count) {
    if (tc_buf_putc(b, (uint8_t)(hi | (count < 15 ? count : 0xf)))) return TC_ERR_NOMEM;
    if (count >= 15) return put_int_obj(b, count);
    return 0;
}

static int put_ref(flat *f, tc_buf *b, const tc_value *v, unsigned refsize) {
    int found;
    uint32_t r = ptr_get(f, v, &found);
    return put_be(b, r, refsize);
}

static int put_object(flat *f, tc_buf *b, const tc_value *v, unsigned refsize) {
    int r = 0;
    switch (v->type) {
    case TC_BOOL: return tc_buf_putc(b, v->u.b ? 0x09 : 0x08);
    case TC_INT:
        if (v->u.i.is128) {
            if (tc_buf_putc(b, 0x14)) return TC_ERR_NOMEM;
            if (put_be(b, (uint64_t)v->u.i.hi, 8)) return TC_ERR_NOMEM;
            return put_be(b, v->u.i.lo, 8);
        }
        return put_int_obj(b, v->u.i.lo);
    case TC_REAL:
        if (v->u.r.is32) {
            float fl = (float)v->u.r.d;
            uint32_t bits;
            memcpy(&bits, &fl, 4);
            if (tc_buf_putc(b, 0x22)) return TC_ERR_NOMEM;
            return put_be(b, bits, 4);
        } else {
            uint64_t bits;
            memcpy(&bits, &v->u.r.d, 8);
            if (tc_buf_putc(b, 0x23)) return TC_ERR_NOMEM;
            return put_be(b, bits, 8);
        }
    case TC_DATE: {
        uint64_t bits;
        memcpy(&bits, &v->u.date, 8);
        if (tc_buf_putc(b, 0x33)) return TC_ERR_NOMEM;
        return put_be(b, bits, 8);
    }
    case TC_DATA:
        if (put_marker_count(b, 0x40, v->u.data.n)) return TC_ERR_NOMEM;
        return tc_buf_put(b, v->u.data.p, v->u.data.n);
    case TC_STRING: {
        int ascii = 1;
        for (size_t i = 0; i < v->u.str.n; i++)
            if (v->u.str.u[i] > 0x7f) { ascii = 0; break; }
        if (put_marker_count(b, ascii ? 0x50 : 0x60, v->u.str.n)) return TC_ERR_NOMEM;
        for (size_t i = 0; i < v->u.str.n && !r; i++)
            r = ascii ? tc_buf_putc(b, (uint8_t)v->u.str.u[i]) : put_be(b, v->u.str.u[i], 2);
        return r;
    }
    case TC_UID: {
        uint64_t x = v->u.uid;
        unsigned n = x <= 0xff ? 1 : x <= 0xffff ? 2 : x <= 0xffffffffULL ? 4 : 8;
        if (tc_buf_putc(b, (uint8_t)(0x80 | (n - 1)))) return TC_ERR_NOMEM;
        return put_be(b, x, n);
    }
    case TC_ARRAY:
        if (put_marker_count(b, 0xa0, v->u.arr.n)) return TC_ERR_NOMEM;
        for (size_t i = 0; i < v->u.arr.n && !r; i++) r = put_ref(f, b, v->u.arr.items[i], refsize);
        return r;
    case TC_DICT:
        if (put_marker_count(b, 0xd0, v->u.dict.n)) return TC_ERR_NOMEM;
        for (size_t i = 0; i < v->u.dict.n && !r; i++) r = put_ref(f, b, v->u.dict.keys[i], refsize);
        for (size_t i = 0; i < v->u.dict.n && !r; i++) r = put_ref(f, b, v->u.dict.vals[i], refsize);
        return r;
    default: return TC_ERR_PLIST_WRITE_INVALID;
    }
}

int tc_bplist_write(const tc_value *root, tc_unique_policy pol, tc_buf *out, tc_error *err) {
    flat f;
    memset(&f, 0, sizeof f);
    f.pol = pol;
    int r = flatten(&f, root, 0, err);
    uint64_t *offsets = NULL;
    if (r) goto done;
    offsets = malloc((f.n ? f.n : 1) * sizeof *offsets);
    if (!offsets) { r = TC_ERR_NOMEM; goto done; }
    size_t base = out->n;
    if ((r = tc_buf_put(out, "bplist00", 8))) goto done;
    unsigned refsize = byte_count(f.n);
    for (size_t i = 0; i < f.n; i++) {
        offsets[i] = out->n - base;
        if ((r = put_object(&f, out, f.objs[i], refsize))) goto done;
    }
    uint64_t table = out->n - base;
    unsigned offsize = byte_count(table);
    for (size_t i = 0; i < f.n; i++)
        if ((r = put_be(out, offsets[i], offsize))) goto done;
    uint8_t trailer[32];
    memset(trailer, 0, sizeof trailer);
    trailer[6] = (uint8_t)offsize;
    trailer[7] = (uint8_t)refsize;
    for (int i = 0; i < 8; i++) {
        trailer[8 + i] = (uint8_t)((uint64_t)f.n >> (56 - 8 * i));
        trailer[24 + i] = (uint8_t)(table >> (56 - 8 * i));
    }
    r = tc_buf_put(out, trailer, 32);
done:
    if (r == TC_ERR_NOMEM) tc_seterr(err, TC_ERR_NOMEM, "out of memory");
    free(offsets);
    free(f.objs);
    free(f.pkeys);
    free(f.pvals);
    free(f.uslots);
    return r;
}

/* ---------- reader ---------- */

typedef struct {
    const uint8_t *p;
    size_t n;
    uint64_t table, nobj, top;
    unsigned offsize, refsize;
    tc_value **cache;
    uint8_t *busy;
    tc_error *err;
} rd;

static uint64_t get_be(const uint8_t *p, unsigned n) {
    uint64_t v = 0;
    for (unsigned i = 0; i < n; i++) v = (v << 8) | p[i];
    return v;
}

#define CORRUPT(...) do { tc_seterr(R->err, TC_ERR_PLIST_READ_CORRUPT, __VA_ARGS__); return NULL; } while (0)

static tc_value *read_obj(rd *R, uint64_t ref, int depth);

/* Object bytes must lie in [8, table). */
static int avail(rd *R, uint64_t off, uint64_t need) {
    return off >= 8 && off <= R->table && need <= R->table - off;
}

static int read_count(rd *R, uint64_t *off, uint8_t marker, uint64_t *count) {
    if ((marker & 0xf) != 0xf) {
        *count = marker & 0xf;
        return 1;
    }
    if (!avail(R, *off, 1)) return 0;
    uint8_t m = R->p[*off];
    if ((m & 0xf0) != 0x10 || (m & 0xf) > 3) return 0;
    unsigned n = 1u << (m & 0xf);
    if (!avail(R, *off + 1, n)) return 0;
    *count = get_be(R->p + *off + 1, n);
    *off += 1 + n;
    return 1;
}

static int read_ref(rd *R, uint64_t at, uint64_t *ref) {
    if (!avail(R, at, R->refsize)) return 0;
    *ref = get_be(R->p + at, R->refsize);
    return *ref < R->nobj;
}

static tc_value *read_obj_uncached(rd *R, uint64_t ref, int depth) {
    const uint8_t *p = R->p;
    uint64_t off = get_be(p + R->table + ref * R->offsize, R->offsize);
    if (!avail(R, off, 1)) CORRUPT("object %llu offset out of range", (unsigned long long)ref);
    uint8_t m = p[off];
    uint64_t at = off + 1, cnt;
    switch (m >> 4) {
    case 0x0:
        if (m == 0x08 || m == 0x09) return tc_bool(m == 0x09);
        CORRUPT("unknown marker 0x%02x", m);
    case 0x1: {
        unsigned k = m & 0xf;
        if (k > 4) CORRUPT("bad integer width");
        unsigned n = 1u << k;
        if (!avail(R, at, n)) CORRUPT("integer out of range");
        if (n == 16) return tc_int128((int64_t)get_be(p + at, 8), get_be(p + at + 8, 8));
        uint64_t v = get_be(p + at, n);
        return n == 8 ? tc_int((int64_t)v) : tc_uint(v);
    }
    case 0x2: {
        if (m == 0x22 && avail(R, at, 4)) {
            uint32_t b = (uint32_t)get_be(p + at, 4);
            float fl;
            memcpy(&fl, &b, 4);
            return tc_real32(fl);
        }
        if (m == 0x23 && avail(R, at, 8)) {
            uint64_t b = get_be(p + at, 8);
            double d;
            memcpy(&d, &b, 8);
            return tc_real(d);
        }
        CORRUPT("bad real");
    }
    case 0x3: {
        if (m != 0x33 || !avail(R, at, 8)) CORRUPT("bad date");
        uint64_t b = get_be(p + at, 8);
        double d;
        memcpy(&d, &b, 8);
        return tc_date(d);
    }
    case 0x4:
        if (!read_count(R, &at, m, &cnt) || !avail(R, at, cnt)) CORRUPT("bad data");
        return tc_data(p + at, (size_t)cnt);
    case 0x5: {
        if (!read_count(R, &at, m, &cnt) || !avail(R, at, cnt)) CORRUPT("bad ASCII string");
        uint16_t *u = malloc(cnt ? cnt * 2 : 1);
        if (!u) return NULL;
        for (uint64_t i = 0; i < cnt; i++) {
            if (p[at + i] > 0x7f) {
                free(u);
                CORRUPT("non-ASCII byte in ASCII string");
            }
            u[i] = p[at + i];
        }
        tc_value *v = tc_string_utf16(u, (size_t)cnt);
        free(u);
        return v;
    }
    case 0x6: {
        if (!read_count(R, &at, m, &cnt) || cnt > UINT64_MAX / 2 || !avail(R, at, cnt * 2)) CORRUPT("bad UTF-16 string");
        uint16_t *u = malloc(cnt ? cnt * 2 : 1);
        if (!u) return NULL;
        for (uint64_t i = 0; i < cnt; i++) u[i] = (uint16_t)get_be(p + at + 2 * i, 2);
        tc_value *v = tc_string_utf16(u, (size_t)cnt);
        free(u);
        return v;
    }
    case 0x8: {
        unsigned n = (m & 0xf) + 1;
        if (n > 8 || !avail(R, at, n)) CORRUPT("bad UID");
        return tc_uid(get_be(p + at, n));
    }
    case 0xa:
    case 0xc: {
        if ((m >> 4) == 0xc) {
            tc_error e = {0};
            tc_unsupported("bplist_set", &e);
            CORRUPT("set objects (0xC_) are not supported");
        }
        if (!read_count(R, &at, m, &cnt) || cnt > UINT64_MAX / R->refsize || !avail(R, at, cnt * R->refsize)) CORRUPT("bad array");
        tc_value *a = tc_array();
        if (!a) return NULL;
        for (uint64_t i = 0; i < cnt; i++) {
            uint64_t r;
            if (!read_ref(R, at + i * R->refsize, &r)) {
                tc_release(a);
                CORRUPT("bad object reference");
            }
            tc_value *item = read_obj(R, r, depth + 1);
            if (!item || tc_array_append(a, item)) {
                tc_release(item);
                tc_release(a);
                return NULL;
            }
            tc_release(item);
        }
        return a;
    }
    case 0xd: {
        if (!read_count(R, &at, m, &cnt) || cnt > UINT64_MAX / 2 / R->refsize || !avail(R, at, cnt * 2 * R->refsize)) CORRUPT("bad dictionary");
        tc_value *d = tc_dict();
        if (!d) return NULL;
        for (uint64_t i = 0; i < cnt; i++) {
            uint64_t kr, vr;
            if (!read_ref(R, at + i * R->refsize, &kr) || !read_ref(R, at + (cnt + i) * R->refsize, &vr)) {
                tc_release(d);
                CORRUPT("bad object reference");
            }
            tc_value *k = read_obj(R, kr, depth + 1);
            if (k && k->type != TC_STRING) {
                tc_release(k);
                tc_release(d);
                CORRUPT("dictionary key is not a string");
            }
            tc_value *v = k ? read_obj(R, vr, depth + 1) : NULL;
            if (!k || !v || tc_dict_set(d, k, v)) {
                tc_release(k);
                tc_release(v);
                tc_release(d);
                return NULL;
            }
            tc_release(k);
            tc_release(v);
        }
        return d;
    }
    default: CORRUPT("unknown marker 0x%02x", m);
    }
}

static tc_value *read_obj(rd *R, uint64_t ref, int depth) {
    if (depth > TC_MAX_DEPTH) CORRUPT("nested too deeply");
    if (R->cache[ref]) return tc_retain(R->cache[ref]);
    if (R->busy[ref]) CORRUPT("object %llu contains itself", (unsigned long long)ref);
    R->busy[ref] = 1;
    tc_value *v = read_obj_uncached(R, ref, depth);
    R->busy[ref] = 0;
    if (!v) {
        tc_seterr(R->err, TC_ERR_NOMEM, "out of memory");
        return NULL;
    }
    R->cache[ref] = tc_retain(v);
    return v;
}

tc_value *tc_bplist_read(const uint8_t *p, size_t n, tc_error *err) {
    rd Rv = {0}, *R = &Rv;
    R->p = p;
    R->n = n;
    R->err = err;
    if (n < 8 + 32 || memcmp(p, "bplist00", 8)) CORRUPT("not a bplist00");
    const uint8_t *t = p + n - 32;
    R->offsize = t[6];
    R->refsize = t[7];
    R->nobj = get_be(t + 8, 8);
    R->top = get_be(t + 16, 8);
    R->table = get_be(t + 24, 8);
    int okw = (R->offsize == 1 || R->offsize == 2 || R->offsize == 4 || R->offsize == 8) &&
              (R->refsize == 1 || R->refsize == 2 || R->refsize == 4 || R->refsize == 8);
    if (!okw || R->nobj < 1 || R->top >= R->nobj || R->table < 9 || R->table > n - 32)
        CORRUPT("bad trailer");
    if (R->nobj > (n - 32 - R->table) / R->offsize) CORRUPT("offset table out of range");
    if (R->refsize < 8 && (1ULL << (8 * R->refsize)) <= R->nobj) CORRUPT("reference size too small");
    if (R->offsize < 8 && (1ULL << (8 * R->offsize)) <= R->table) CORRUPT("offset size too small");
    R->cache = calloc((size_t)R->nobj, sizeof *R->cache);
    R->busy = calloc((size_t)R->nobj, 1);
    tc_value *root = NULL;
    if (R->cache && R->busy) root = read_obj(R, R->top, 0);
    else tc_seterr(err, TC_ERR_NOMEM, "out of memory");
    if (R->cache)
        for (uint64_t i = 0; i < R->nobj; i++) tc_release(R->cache[i]);
    free(R->cache);
    free(R->busy);
    return root;
}
