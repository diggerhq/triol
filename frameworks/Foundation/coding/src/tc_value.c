/* Property-list value tree, growable buffers, UTF conversions. Original code. */
#include "tc_internal.h"

#include <math.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---------- unsupported hook ---------- */
static void default_unsupported(const char *what) {
    fprintf(stderr, "tcoding: UNSUPPORTED %s\n", what);
}
static tc_unsupported_hook g_unsupported = default_unsupported;

void tc_set_unsupported_hook(tc_unsupported_hook hook) {
    g_unsupported = hook ? hook : default_unsupported;
}

int tc_unsupported(const char *what, tc_error *err) {
    g_unsupported(what);
    tc_seterr(err, TC_ERR_UNSUPPORTED, "unsupported: %s", what);
    return TC_ERR_UNSUPPORTED;
}

void tc_seterr(tc_error *err, int code, const char *fmt, ...) {
    if (!err || err->code) return; /* first error wins */
    err->code = code;
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(err->message, sizeof err->message, fmt, ap);
    va_end(ap);
}

/* ---------- buffers ---------- */
void tc_buf_free(tc_buf *b) {
    free(b->p);
    b->p = NULL;
    b->n = b->cap = 0;
}

int tc_buf_put(tc_buf *b, const void *p, size_t n) {
    if (n > SIZE_MAX - b->n) return TC_ERR_NOMEM;
    if (b->n + n > b->cap) {
        size_t cap = b->cap ? b->cap : 256;
        while (cap < b->n + n) {
            if (cap > SIZE_MAX / 2) return TC_ERR_NOMEM;
            cap *= 2;
        }
        uint8_t *np = realloc(b->p, cap);
        if (!np) return TC_ERR_NOMEM;
        b->p = np;
        b->cap = cap;
    }
    if (n) memcpy(b->p + b->n, p, n);
    b->n += n;
    return 0;
}

int tc_buf_putc(tc_buf *b, uint8_t c) { return tc_buf_put(b, &c, 1); }
int tc_buf_puts(tc_buf *b, const char *s) { return tc_buf_put(b, s, strlen(s)); }

int tc_buf_printf(tc_buf *b, const char *fmt, ...) {
    char tmp[128];
    va_list ap;
    va_start(ap, fmt);
    int k = vsnprintf(tmp, sizeof tmp, fmt, ap);
    va_end(ap);
    if (k < 0 || (size_t)k >= sizeof tmp) return TC_ERR_NOMEM;
    return tc_buf_put(b, tmp, (size_t)k);
}

/* ---------- values ---------- */
static tc_value *mk(tc_type t) {
    tc_value *v = calloc(1, sizeof *v);
    if (v) {
        v->type = t;
        v->refs = 1;
    }
    return v;
}

/* Immortal values (the two booleans, like kCFBooleanTrue/False) keep refs 0. */
static tc_value g_false = {TC_BOOL, 0, {.b = 0}}, g_true = {TC_BOOL, 0, {.b = 1}};

tc_value *tc_retain(tc_value *v) {
    if (v && v->refs) v->refs++;
    return v;
}

void tc_release(tc_value *v) {
    if (!v || !v->refs || --v->refs) return;
    switch (v->type) {
    case TC_DATA: free(v->u.data.p); break;
    case TC_STRING: free(v->u.str.u); break;
    case TC_ARRAY:
        for (size_t i = 0; i < v->u.arr.n; i++) tc_release(v->u.arr.items[i]);
        free(v->u.arr.items);
        break;
    case TC_DICT:
        for (size_t i = 0; i < v->u.dict.n; i++) {
            tc_release(v->u.dict.keys[i]);
            tc_release(v->u.dict.vals[i]);
        }
        free(v->u.dict.keys);
        free(v->u.dict.vals);
        break;
    default: break;
    }
    free(v);
}

tc_type tc_type_of(const tc_value *v) { return v->type; }

/* Booleans are singletons, so a plist repeats the same pointer exactly as a
 * CF plist repeats kCFBooleanTrue; the binary writer depends on that. */
tc_value *tc_bool(int b) { return b ? &g_true : &g_false; }

tc_value *tc_int128(int64_t hi, uint64_t lo) {
    tc_value *v = mk(TC_INT);
    if (v) {
        v->u.i.hi = hi;
        v->u.i.lo = lo;
        /* CF keeps a value that fits SInt64 as SInt64. */
        v->u.i.is128 = !((hi == 0 && lo <= (uint64_t)INT64_MAX) ||
                         (hi == -1 && lo > (uint64_t)INT64_MAX));
    }
    return v;
}

tc_value *tc_int(int64_t i) { return tc_int128(i < 0 ? -1 : 0, (uint64_t)i); }
tc_value *tc_uint(uint64_t u) { return tc_int128(0, u); }

tc_value *tc_real(double d) {
    tc_value *v = mk(TC_REAL);
    if (v) v->u.r.d = d;
    return v;
}

tc_value *tc_real32(float f) {
    tc_value *v = mk(TC_REAL);
    if (v) {
        v->u.r.d = (double)f;
        v->u.r.is32 = 1;
    }
    return v;
}

tc_value *tc_date(double t) {
    tc_value *v = mk(TC_DATE);
    if (v) v->u.date = t;
    return v;
}

tc_value *tc_data(const void *bytes, size_t n) {
    tc_value *v = mk(TC_DATA);
    if (!v) return NULL;
    v->u.data.p = malloc(n ? n : 1);
    if (!v->u.data.p) {
        free(v);
        return NULL;
    }
    if (n) memcpy(v->u.data.p, bytes, n);
    v->u.data.n = n;
    return v;
}

tc_value *tc_string_utf16(const uint16_t *u, size_t n) {
    tc_value *v = mk(TC_STRING);
    if (!v) return NULL;
    if (n > SIZE_MAX / 2) {
        free(v);
        return NULL;
    }
    v->u.str.u = malloc(n ? n * 2 : 1);
    if (!v->u.str.u) {
        free(v);
        return NULL;
    }
    if (n) memcpy(v->u.str.u, u, n * 2);
    v->u.str.n = n;
    return v;
}

/* Decodes one UTF-8 scalar; returns length or 0 when invalid. */
size_t tc_utf8_decode(const uint8_t *s, size_t n, uint32_t *cp) {
    if (!n) return 0;
    uint8_t c = s[0];
    if (c < 0x80) {
        *cp = c;
        return 1;
    }
    size_t len;
    uint32_t v, min;
    if ((c & 0xe0) == 0xc0) { len = 2; v = c & 0x1f; min = 0x80; }
    else if ((c & 0xf0) == 0xe0) { len = 3; v = c & 0x0f; min = 0x800; }
    else if ((c & 0xf8) == 0xf0) { len = 4; v = c & 0x07; min = 0x10000; }
    else return 0;
    if (n < len) return 0;
    for (size_t i = 1; i < len; i++) {
        if ((s[i] & 0xc0) != 0x80) return 0;
        v = (v << 6) | (s[i] & 0x3f);
    }
    if (v < min || v > 0x10ffff || (v >= 0xd800 && v <= 0xdfff)) return 0;
    *cp = v;
    return len;
}

tc_value *tc_string_utf8(const char *s, size_t n) {
    uint16_t *u = malloc(n ? n * 2 : 1); /* UTF-16 units <= UTF-8 bytes */
    if (!u) return NULL;
    size_t k = 0;
    for (size_t i = 0; i < n;) {
        uint32_t cp;
        size_t l = tc_utf8_decode((const uint8_t *)s + i, n - i, &cp);
        if (!l) {
            free(u);
            return NULL;
        }
        i += l;
        if (cp >= 0x10000) {
            cp -= 0x10000;
            u[k++] = (uint16_t)(0xd800 | (cp >> 10));
            u[k++] = (uint16_t)(0xdc00 | (cp & 0x3ff));
        } else {
            u[k++] = (uint16_t)cp;
        }
    }
    tc_value *v = tc_string_utf16(u, k);
    free(u);
    return v;
}

tc_value *tc_string_cstr(const char *s) { return tc_string_utf8(s, strlen(s)); }

tc_value *tc_array(void) { return mk(TC_ARRAY); }
tc_value *tc_dict(void) { return mk(TC_DICT); }

tc_value *tc_uid(uint64_t x) {
    tc_value *v = mk(TC_UID);
    if (v) v->u.uid = x;
    return v;
}

tc_value *tc_null(void) { return mk(TC_NULL); }

int tc_array_append(tc_value *a, tc_value *item) {
    if (!a || a->type != TC_ARRAY || !item) return TC_ERR_NOMEM;
    if (a->u.arr.n == a->u.arr.cap) {
        size_t cap = a->u.arr.cap ? a->u.arr.cap * 2 : 4;
        tc_value **ni = realloc(a->u.arr.items, cap * sizeof *ni);
        if (!ni) return TC_ERR_NOMEM;
        a->u.arr.items = ni;
        a->u.arr.cap = cap;
    }
    a->u.arr.items[a->u.arr.n++] = tc_retain(item);
    return 0;
}

int tc_dict_set(tc_value *d, tc_value *key, tc_value *val) {
    if (!d || d->type != TC_DICT || !key || !val) return TC_ERR_NOMEM;
    for (size_t i = 0; i < d->u.dict.n; i++) {
        if (tc_equal(d->u.dict.keys[i], key)) {
            tc_retain(val);
            tc_release(d->u.dict.vals[i]);
            d->u.dict.vals[i] = val;
            return 0;
        }
    }
    if (d->u.dict.n == d->u.dict.cap) {
        size_t cap = d->u.dict.cap ? d->u.dict.cap * 2 : 4;
        tc_value **nk = realloc(d->u.dict.keys, cap * sizeof *nk);
        if (!nk) return TC_ERR_NOMEM;
        d->u.dict.keys = nk;
        tc_value **nv = realloc(d->u.dict.vals, cap * sizeof *nv);
        if (!nv) return TC_ERR_NOMEM;
        d->u.dict.vals = nv;
        d->u.dict.cap = cap;
    }
    d->u.dict.keys[d->u.dict.n] = tc_retain(key);
    d->u.dict.vals[d->u.dict.n] = tc_retain(val);
    d->u.dict.n++;
    return 0;
}

int tc_dict_set_cstr(tc_value *d, const char *key, tc_value *val) {
    tc_value *k = tc_string_cstr(key);
    if (!k) return TC_ERR_NOMEM;
    int r = tc_dict_set(d, k, val);
    tc_release(k);
    return r;
}

int tc_bool_value(const tc_value *v) { return v->type == TC_BOOL && v->u.b; }
int tc_int_is128(const tc_value *v) { return v->type == TC_INT && v->u.i.is128; }
int64_t tc_int_value(const tc_value *v) {
    if (v->type == TC_INT) return (int64_t)v->u.i.lo;
    if (v->type == TC_REAL) return (int64_t)v->u.r.d;
    if (v->type == TC_BOOL) return v->u.b;
    return 0;
}
void tc_int128_value(const tc_value *v, int64_t *hi, uint64_t *lo) {
    *hi = v->u.i.hi;
    *lo = v->u.i.lo;
}
double tc_int_as_double(const tc_value *v) {
    if (v->u.i.hi == 0) return (double)v->u.i.lo;
    if (v->u.i.hi == -1) return (double)(int64_t)v->u.i.lo;
    return ldexp((double)v->u.i.hi, 64) + (double)v->u.i.lo;
}
double tc_real_value(const tc_value *v) {
    if (v->type == TC_REAL) return v->u.r.d;
    if (v->type == TC_INT) return tc_int_as_double(v);
    if (v->type == TC_BOOL) return v->u.b;
    return 0;
}
int tc_real_is32(const tc_value *v) { return v->type == TC_REAL && v->u.r.is32; }
double tc_date_value(const tc_value *v) { return v->u.date; }
const uint8_t *tc_data_bytes(const tc_value *v, size_t *n) {
    *n = v->u.data.n;
    return v->u.data.p;
}
const uint16_t *tc_string_chars(const tc_value *v, size_t *n) {
    *n = v->u.str.n;
    return v->u.str.u;
}

char *tc_string_dup_utf8(const tc_value *v) {
    size_t n = v->u.str.n;
    char *o = malloc(n * 3 + 1);
    if (!o) return NULL;
    size_t k = 0;
    const uint16_t *u = v->u.str.u;
    for (size_t i = 0; i < n; i++) {
        uint32_t cp = u[i];
        if (cp >= 0xd800 && cp <= 0xdbff && i + 1 < n && u[i + 1] >= 0xdc00 && u[i + 1] <= 0xdfff) {
            cp = 0x10000 + ((cp - 0xd800) << 10) + (u[i + 1] - 0xdc00);
            i++;
        } else if (cp >= 0xd800 && cp <= 0xdfff) {
            cp = 0xfffd;
        }
        k += tc_utf8_encode(cp, (uint8_t *)o + k);
    }
    o[k] = 0;
    return o;
}

size_t tc_utf8_encode(uint32_t cp, uint8_t *o) {
    if (cp < 0x80) { o[0] = (uint8_t)cp; return 1; }
    if (cp < 0x800) { o[0] = (uint8_t)(0xc0 | (cp >> 6)); o[1] = (uint8_t)(0x80 | (cp & 0x3f)); return 2; }
    if (cp < 0x10000) {
        o[0] = (uint8_t)(0xe0 | (cp >> 12));
        o[1] = (uint8_t)(0x80 | ((cp >> 6) & 0x3f));
        o[2] = (uint8_t)(0x80 | (cp & 0x3f));
        return 3;
    }
    o[0] = (uint8_t)(0xf0 | (cp >> 18));
    o[1] = (uint8_t)(0x80 | ((cp >> 12) & 0x3f));
    o[2] = (uint8_t)(0x80 | ((cp >> 6) & 0x3f));
    o[3] = (uint8_t)(0x80 | (cp & 0x3f));
    return 4;
}

int tc_string_eq_cstr(const tc_value *v, const char *a) {
    if (!v || v->type != TC_STRING) return 0;
    size_t n = strlen(a);
    if (n != v->u.str.n) return 0;
    for (size_t i = 0; i < n; i++)
        if (v->u.str.u[i] != (uint8_t)a[i]) return 0;
    return 1;
}

size_t tc_count(const tc_value *v) {
    if (v->type == TC_ARRAY) return v->u.arr.n;
    if (v->type == TC_DICT) return v->u.dict.n;
    return 0;
}
tc_value *tc_array_get(const tc_value *v, size_t i) { return i < v->u.arr.n ? v->u.arr.items[i] : NULL; }
tc_value *tc_dict_key_at(const tc_value *v, size_t i) { return i < v->u.dict.n ? v->u.dict.keys[i] : NULL; }
tc_value *tc_dict_val_at(const tc_value *v, size_t i) { return i < v->u.dict.n ? v->u.dict.vals[i] : NULL; }
tc_value *tc_dict_get(const tc_value *v, const tc_value *key) {
    if (!v || v->type != TC_DICT) return NULL;
    for (size_t i = 0; i < v->u.dict.n; i++)
        if (tc_equal(v->u.dict.keys[i], key)) return v->u.dict.vals[i];
    return NULL;
}
tc_value *tc_dict_get_cstr(const tc_value *v, const char *key) {
    if (!v || v->type != TC_DICT) return NULL;
    for (size_t i = 0; i < v->u.dict.n; i++)
        if (tc_string_eq_cstr(v->u.dict.keys[i], key)) return v->u.dict.vals[i];
    return NULL;
}
uint64_t tc_uid_value(const tc_value *v) { return v->u.uid; }

/* NSNumber/CFNumber comparison: integers exactly, otherwise as doubles with
 * NaN equal to NaN (CFNumberCompare's order puts NaN in one class). */
int tc_number_equal(const tc_value *a, const tc_value *b) {
    if (a->type == TC_INT && b->type == TC_INT)
        return a->u.i.hi == b->u.i.hi && a->u.i.lo == b->u.i.lo;
    double x = tc_real_value(a), y = tc_real_value(b);
    if (isnan(x) || isnan(y)) return isnan(x) && isnan(y);
    if (a->type == TC_INT && !(x == y)) return 0;
    if (b->type == TC_INT && !(x == y)) return 0;
    if (a->type == TC_INT || b->type == TC_INT) {
        /* exact check: the real must be integral and equal the integer */
        const tc_value *iv = a->type == TC_INT ? a : b;
        double r = a->type == TC_INT ? y : x;
        if (r != floor(r)) return 0;
        if (iv->u.i.is128) return tc_int_as_double(iv) == r;
        if (r < -9223372036854775808.0 || r >= 9223372036854775808.0) return 0;
        return (int64_t)r == (int64_t)iv->u.i.lo;
    }
    return x == y;
}

int tc_equal(const tc_value *a, const tc_value *b) {
    if (a == b) return 1;
    if (!a || !b) return 0;
    int an = a->type == TC_INT || a->type == TC_REAL;
    int bn = b->type == TC_INT || b->type == TC_REAL;
    if (an && bn) return tc_number_equal(a, b);
    if (a->type != b->type) return 0;
    switch (a->type) {
    case TC_BOOL: return a->u.b == b->u.b;
    case TC_DATE: return a->u.date == b->u.date;
    case TC_DATA: return a->u.data.n == b->u.data.n && !memcmp(a->u.data.p, b->u.data.p, a->u.data.n);
    case TC_STRING: return a->u.str.n == b->u.str.n && !memcmp(a->u.str.u, b->u.str.u, a->u.str.n * 2);
    case TC_UID: return a->u.uid == b->u.uid;
    case TC_NULL: return 1;
    case TC_ARRAY:
        if (a->u.arr.n != b->u.arr.n) return 0;
        for (size_t i = 0; i < a->u.arr.n; i++)
            if (!tc_equal(a->u.arr.items[i], b->u.arr.items[i])) return 0;
        return 1;
    case TC_DICT:
        if (a->u.dict.n != b->u.dict.n) return 0;
        for (size_t i = 0; i < a->u.dict.n; i++) {
            const tc_value *o = tc_dict_get(b, a->u.dict.keys[i]);
            if (!o || !tc_equal(a->u.dict.vals[i], o)) return 0;
        }
        return 1;
    default: return 0;
    }
}

/* UTF-16 code-unit order (CFStringCompare with no options agrees on ASCII). */
int tc_string_compare(const tc_value *a, const tc_value *b) {
    size_t n = a->u.str.n < b->u.str.n ? a->u.str.n : b->u.str.n;
    for (size_t i = 0; i < n; i++)
        if (a->u.str.u[i] != b->u.str.u[i]) return a->u.str.u[i] < b->u.str.u[i] ? -1 : 1;
    return a->u.str.n < b->u.str.n ? -1 : a->u.str.n > b->u.str.n;
}

int tc_plist_is_valid_depth(const tc_value *v, int depth) {
    if (!v || depth > TC_MAX_DEPTH) return 0;
    switch (v->type) {
    case TC_NULL: return 0;
    case TC_ARRAY:
        for (size_t i = 0; i < v->u.arr.n; i++)
            if (!tc_plist_is_valid_depth(v->u.arr.items[i], depth + 1)) return 0;
        return 1;
    case TC_DICT:
        for (size_t i = 0; i < v->u.dict.n; i++) {
            if (v->u.dict.keys[i]->type != TC_STRING) return 0;
            if (!tc_plist_is_valid_depth(v->u.dict.vals[i], depth + 1)) return 0;
        }
        return 1;
    default: return 1;
    }
}

int tc_plist_is_valid(const tc_value *v, tc_plist_format fmt) {
    if (fmt != TC_FORMAT_XML && fmt != TC_FORMAT_BINARY) return 0;
    return tc_plist_is_valid_depth(v, 0);
}
