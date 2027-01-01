/* NSJSONSerialization: RFC 8259 reader and writer over tc_value.
 * Original code. Output conventions (escapes, pretty-print layout, sorted-key
 * comparison, number spelling) follow swift-corelibs-foundation's
 * JSONSerialization, read as data; see PROVENANCE.json. */
#include "tc_internal.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ------------------------------------------------------------------ */
/* validity                                                           */

static int json_valid(const tc_value *v, int depth) {
    if (!v || depth > TC_MAX_DEPTH) return 0;
    switch (v->type) {
    case TC_STRING: case TC_BOOL: case TC_NULL: case TC_INT: return 1;
    case TC_REAL: return isfinite(v->u.r.d);
    case TC_ARRAY:
        for (size_t i = 0; i < v->u.arr.n; i++)
            if (!json_valid(v->u.arr.items[i], depth + 1)) return 0;
        return 1;
    case TC_DICT:
        for (size_t i = 0; i < v->u.dict.n; i++)
            if (v->u.dict.keys[i]->type != TC_STRING ||
                !json_valid(v->u.dict.vals[i], depth + 1)) return 0;
        return 1;
    default: return 0;
    }
}

int tc_json_is_valid(const tc_value *v) {
    return v && (v->type == TC_ARRAY || v->type == TC_DICT) && json_valid(v, 0);
}

/* ------------------------------------------------------------------ */
/* writer                                                             */

typedef struct {
    tc_buf *b;
    unsigned opts;
    int indent;
    tc_error *err;
} jw;

static int put_string(jw *W, const tc_value *s) {
    tc_buf *b = W->b;
    if (tc_buf_putc(b, '"')) return -1;
    const uint16_t *u = s->u.str.u;
    size_t n = s->u.str.n;
    for (size_t i = 0; i < n; i++) {
        uint32_t c = u[i];
        if (c >= 0xd800 && c <= 0xdbff && i + 1 < n && u[i + 1] >= 0xdc00 && u[i + 1] <= 0xdfff) {
            c = 0x10000 + ((c - 0xd800) << 10) + (u[i + 1] - 0xdc00);
            i++;
        } else if (c >= 0xd800 && c <= 0xdfff) {
            c = 0xfffd;
        }
        const char *esc = NULL;
        switch (c) {
        case '"': esc = "\\\""; break;
        case '\\': esc = "\\\\"; break;
        case '/': if (!(W->opts & TC_JSON_WRITE_NO_ESCAPE_SLASHES)) esc = "\\/"; break;
        case '\b': esc = "\\b"; break;
        case '\f': esc = "\\f"; break;
        case '\n': esc = "\\n"; break;
        case '\r': esc = "\\r"; break;
        case '\t': esc = "\\t"; break;
        default: break;
        }
        int r;
        if (esc) r = tc_buf_puts(b, esc);
        else if (c < 0x20) r = tc_buf_printf(b, "\\u%04x", (unsigned)c);
        else {
            uint8_t o[4];
            r = tc_buf_put(b, o, tc_utf8_encode(c, o));
        }
        if (r) return -1;
    }
    return tc_buf_putc(b, '"');
}

/* Shortest decimal digits that round-trip, then Swift's description layout:
 * plain decimal for 1e-4 <= |x| < 2^53 (with no ".0"), otherwise d.ddde+XX. */
static int put_real(tc_buf *b, double d, int is32) {
    char tmp[64];
    int p;
    for (p = 1; p <= 17; p++) {
        snprintf(tmp, sizeof tmp, "%.*e", p - 1, d);
        if (is32 ? (strtof(tmp, NULL) == (float)d) : (strtod(tmp, NULL) == d)) break;
    }
    /* tmp = [-]D[.DDD]e[+-]XX */
    char digits[32];
    int nd = 0, neg = tmp[0] == '-';
    const char *q = tmp + neg;
    for (; *q && *q != 'e'; q++)
        if (*q != '.') digits[nd++] = *q;
    int exp10 = atoi(q + 1);
    while (nd > 1 && digits[nd - 1] == '0') nd--;
    digits[nd] = 0;
    if (neg && tc_buf_putc(b, '-')) return -1;
    double a = fabs(d);
    if (a == 0 || (a >= 1e-4 && a < 9007199254740992.0)) {
        if (exp10 < 0) {
            if (tc_buf_puts(b, "0.")) return -1;
            for (int i = -1; i > exp10; i--)
                if (tc_buf_putc(b, '0')) return -1;
            return tc_buf_puts(b, digits);
        }
        for (int i = 0; i <= exp10 || i < nd; i++) {
            if (i == exp10 + 1 && tc_buf_putc(b, '.')) return -1;
            if (tc_buf_putc(b, i < nd ? digits[i] : '0')) return -1;
        }
        return 0;
    }
    if (tc_buf_putc(b, digits[0])) return -1;
    if (nd > 1 && (tc_buf_putc(b, '.') || tc_buf_puts(b, digits + 1))) return -1;
    return tc_buf_printf(b, "e%c%02d", exp10 < 0 ? '-' : '+', abs(exp10));
}

/* numeric | caseInsensitive | forcedOrdering comparison of two keys. */
static uint32_t fold(uint32_t c) { return (c >= 'A' && c <= 'Z') ? c + 32 : c; }
static int isdig(uint16_t c) { return c >= '0' && c <= '9'; }

static int key_compare(const tc_value *a, const tc_value *b) {
    const uint16_t *x = a->u.str.u, *y = b->u.str.u;
    size_t nx = a->u.str.n, ny = b->u.str.n, i = 0, j = 0;
    while (i < nx && j < ny) {
        if (isdig(x[i]) && isdig(y[j])) {
            size_t si = i, sj = j;
            while (si < nx && x[si] == '0') si++;
            while (sj < ny && y[sj] == '0') sj++;
            size_t ei = si, ej = sj;
            while (ei < nx && isdig(x[ei])) ei++;
            while (ej < ny && isdig(y[ej])) ej++;
            if (ei - si != ej - sj) return ei - si < ej - sj ? -1 : 1;
            for (size_t k = 0; k < ei - si; k++)
                if (x[si + k] != y[sj + k]) return x[si + k] < y[sj + k] ? -1 : 1;
            i = ei;
            j = ej;
            continue;
        }
        uint32_t cx = fold(x[i]), cy = fold(y[j]);
        if (cx != cy) return cx < cy ? -1 : 1;
        i++;
        j++;
    }
    if (i < nx || j < ny) return i < nx ? 1 : -1;
    return tc_string_compare(a, b); /* forcedOrdering */
}

static int write_value(jw *W, const tc_value *v, int depth);

static int newline_indent(jw *W) {
    if (tc_buf_putc(W->b, '\n')) return -1;
    for (int i = 0; i < W->indent; i++)
        if (tc_buf_puts(W->b, "  ")) return -1;
    return 0;
}

static int write_container(jw *W, const tc_value *v, int depth) {
    int pretty = W->opts & TC_JSON_WRITE_PRETTY, isdict = v->type == TC_DICT;
    size_t n = isdict ? v->u.dict.n : v->u.arr.n;
    size_t *order = NULL;
    if (isdict && n) {
        order = malloc(n * sizeof *order);
        if (!order) return -1;
        for (size_t i = 0; i < n; i++) order[i] = i;
        if (W->opts & TC_JSON_WRITE_SORTED_KEYS) /* insertion sort: stable, n small */
            for (size_t i = 1; i < n; i++)
                for (size_t k = i; k > 0 && key_compare(v->u.dict.keys[order[k - 1]], v->u.dict.keys[order[k]]) > 0; k--) {
                    size_t t = order[k]; order[k] = order[k - 1]; order[k - 1] = t;
                }
    }
    int r = -1;
    if (tc_buf_putc(W->b, isdict ? '{' : '[')) goto out;
    if (pretty) {
        if (tc_buf_putc(W->b, '\n')) goto out;
        W->indent++;
    }
    for (size_t i = 0; i < n; i++) {
        if (i && tc_buf_puts(W->b, pretty ? ",\n" : ",")) goto out;
        if (pretty)
            for (int k = 0; k < W->indent; k++)
                if (tc_buf_puts(W->b, "  ")) goto out;
        if (isdict) {
            if (put_string(W, v->u.dict.keys[order[i]]) ||
                tc_buf_puts(W->b, pretty ? " : " : ":") ||
                write_value(W, v->u.dict.vals[order[i]], depth + 1)) goto out;
        } else if (write_value(W, v->u.arr.items[i], depth + 1)) goto out;
    }
    if (pretty) {
        W->indent--;
        if (newline_indent(W)) goto out;
    }
    r = tc_buf_putc(W->b, isdict ? '}' : ']');
out:
    free(order);
    return r;
}

static int write_value(jw *W, const tc_value *v, int depth) {
    if (depth > TC_MAX_DEPTH) {
        tc_seterr(W->err, TC_ERR_PLIST_WRITE_INVALID, "JSON nesting too deep");
        return -1;
    }
    switch (v->type) {
    case TC_NULL: return tc_buf_puts(W->b, "null");
    case TC_BOOL: return tc_buf_puts(W->b, v->u.b ? "true" : "false");
    case TC_STRING: return put_string(W, v);
    case TC_INT: {
        char t[48];
        tc_format_int(v, t);
        return tc_buf_puts(W->b, t);
    }
    case TC_REAL:
        if (!isfinite(v->u.r.d)) {
            tc_seterr(W->err, TC_ERR_PLIST_WRITE_INVALID, "Invalid number value (%s) in JSON write",
                      isnan(v->u.r.d) ? "NaN" : "infinite");
            return -1;
        }
        return put_real(W->b, v->u.r.d, v->u.r.is32);
    case TC_ARRAY: case TC_DICT: return write_container(W, v, depth);
    default:
        tc_seterr(W->err, TC_ERR_PLIST_WRITE_INVALID, "Invalid type in JSON write");
        return -1;
    }
}

int tc_json_write(const tc_value *v, unsigned opts, tc_buf *out, tc_error *err) {
    if (err) err->code = 0;
    if (!v || (!(opts & TC_JSON_WRITE_FRAGMENTS) && v->type != TC_ARRAY && v->type != TC_DICT)) {
        tc_seterr(err, TC_ERR_PLIST_WRITE_INVALID, "Invalid top-level type in JSON write");
        return TC_ERR_PLIST_WRITE_INVALID;
    }
    if (!json_valid(v, 0)) { /* report the precise reason through write_value */
        jw W = {&(tc_buf){0}, opts, 0, err};
        write_value(&W, v, 0);
        tc_buf_free(W.b);
        if (!err || !err->code) tc_seterr(err, TC_ERR_PLIST_WRITE_INVALID, "Invalid type in JSON write");
        return TC_ERR_PLIST_WRITE_INVALID;
    }
    jw W = {out, opts, 0, err};
    size_t start = out->n;
    if (write_value(&W, v, 0)) {
        out->n = start;
        if (!err || !err->code) tc_seterr(err, TC_ERR_NOMEM, "out of memory");
        return err ? err->code : TC_ERR_NOMEM;
    }
    return 0;
}

/* ------------------------------------------------------------------ */
/* reader                                                             */

typedef struct {
    const uint8_t *s, *p, *e;
    unsigned opts;
    tc_error *err;
} jr;

static void *jfail(jr *R, const char *what) {
    tc_seterr(R->err, TC_ERR_PLIST_READ_CORRUPT, "%s around character %zu.", what,
              (size_t)(R->p - R->s));
    return NULL;
}

static void skip_ws(jr *R) {
    while (R->p < R->e && (*R->p == ' ' || *R->p == '\t' || *R->p == '\n' || *R->p == '\r')) R->p++;
}

static int hex4(const uint8_t *p, uint32_t *o) {
    uint32_t v = 0;
    for (int i = 0; i < 4; i++) {
        uint8_t c = p[i];
        v <<= 4;
        if (c >= '0' && c <= '9') v |= c - '0';
        else if (c >= 'a' && c <= 'f') v |= c - 'a' + 10;
        else if (c >= 'A' && c <= 'F') v |= c - 'A' + 10;
        else return 0;
    }
    *o = v;
    return 1;
}

static tc_value *read_string(jr *R) {
    R->p++; /* opening quote */
    size_t cap = 16, n = 0;
    uint16_t *u = malloc(cap * sizeof *u);
    if (!u) return jfail(R, "Out of memory");
    for (;;) {
        if (R->p >= R->e) { free(u); return jfail(R, "Unterminated string"); }
        uint8_t c = *R->p;
        uint32_t cp;
        if (c == '"') { R->p++; break; }
        if (c < 0x20) { free(u); return jfail(R, "Unescaped control character"); }
        if (c == '\\') {
            if (R->e - R->p < 2) { free(u); return jfail(R, "Invalid escape sequence"); }
            uint8_t k = R->p[1];
            R->p += 2;
            switch (k) {
            case '"': cp = '"'; break;
            case '\\': cp = '\\'; break;
            case '/': cp = '/'; break;
            case 'b': cp = '\b'; break;
            case 'f': cp = '\f'; break;
            case 'n': cp = '\n'; break;
            case 'r': cp = '\r'; break;
            case 't': cp = '\t'; break;
            case 'u':
                if (R->e - R->p < 4 || !hex4(R->p, &cp)) { free(u); return jfail(R, "Invalid unicode escape sequence"); }
                R->p += 4;
                if (cp >= 0xdc00 && cp <= 0xdfff) { free(u); return jfail(R, "Unable to convert hex escape sequence (no high character) to UTF8-encoded character"); }
                if (cp >= 0xd800 && cp <= 0xdbff) {
                    uint32_t lo;
                    if (R->e - R->p < 6 || R->p[0] != '\\' || R->p[1] != 'u' || !hex4(R->p + 2, &lo) ||
                        lo < 0xdc00 || lo > 0xdfff) {
                        free(u);
                        return jfail(R, "Unable to convert hex escape sequence (no low character) to UTF8-encoded character");
                    }
                    R->p += 6;
                    cp = 0x10000 + ((cp - 0xd800) << 10) + (lo - 0xdc00);
                }
                break;
            default: free(u); R->p -= 2; return jfail(R, "Invalid escape sequence");
            }
        } else {
            size_t l = tc_utf8_decode(R->p, (size_t)(R->e - R->p), &cp);
            if (!l) { free(u); return jfail(R, "Invalid UTF-8"); }
            R->p += l;
        }
        if (n + 2 > cap) {
            uint16_t *nu = realloc(u, (cap *= 2) * sizeof *u);
            if (!nu) { free(u); return jfail(R, "Out of memory"); }
            u = nu;
        }
        if (cp >= 0x10000) {
            u[n++] = (uint16_t)(0xd800 + ((cp - 0x10000) >> 10));
            u[n++] = (uint16_t)(0xdc00 + ((cp - 0x10000) & 0x3ff));
        } else u[n++] = (uint16_t)cp;
    }
    tc_value *s = tc_string_utf16(u, n);
    free(u);
    return s ? s : jfail(R, "Out of memory");
}

static tc_value *read_number(jr *R) {
    const uint8_t *st = R->p, *q = R->p;
    int isint = 1;
    if (q < R->e && *q == '-') q++;
    if (q >= R->e || *q < '0' || *q > '9') return jfail(R, "Invalid value");
    if (*q == '0') {
        q++;
        if (q < R->e && *q >= '0' && *q <= '9') return jfail(R, "Number with leading zero");
    } else while (q < R->e && *q >= '0' && *q <= '9') q++;
    if (q < R->e && *q == '.') {
        isint = 0;
        q++;
        if (q >= R->e || *q < '0' || *q > '9') { R->p = q; return jfail(R, "Invalid number"); }
        while (q < R->e && *q >= '0' && *q <= '9') q++;
    }
    if (q < R->e && (*q == 'e' || *q == 'E')) {
        isint = 0;
        q++;
        if (q < R->e && (*q == '+' || *q == '-')) q++;
        if (q >= R->e || *q < '0' || *q > '9') { R->p = q; return jfail(R, "Invalid number"); }
        while (q < R->e && *q >= '0' && *q <= '9') q++;
    }
    size_t len = (size_t)(q - st);
    char *t = malloc(len + 1);
    if (!t) return jfail(R, "Out of memory");
    memcpy(t, st, len);
    t[len] = 0;
    R->p = q;
    tc_value *v = NULL;
    if (isint) {
        /* int64, then uint64 (NSNumber unsignedLongLong), else double.
         * Apple returns NSDecimalNumber beyond that; see README limits. */
        int neg = t[0] == '-';
        uint64_t acc = 0;
        int ovf = 0;
        for (const char *d = t + neg; *d; d++) {
            unsigned dig = (unsigned)(*d - '0');
            if (acc > (UINT64_MAX - dig) / 10) { ovf = 1; break; }
            acc = acc * 10 + dig;
        }
        if (!ovf && !neg) v = acc <= INT64_MAX ? tc_int((int64_t)acc) : tc_uint(acc);
        else if (!ovf && acc <= (uint64_t)INT64_MAX + 1) v = tc_int((int64_t)(0 - acc));
    }
    if (!v) v = tc_real(strtod(t, NULL));
    free(t);
    return v ? v : jfail(R, "Out of memory");
}

static tc_value *read_value(jr *R, int depth);

static tc_value *read_container(jr *R, int depth) {
    int isdict = *R->p == '{';
    uint8_t close = isdict ? '}' : ']';
    if (depth >= TC_MAX_DEPTH) return jfail(R, "Too many nested arrays or dictionaries");
    R->p++;
    tc_value *c = isdict ? tc_dict() : tc_array();
    if (!c) return jfail(R, "Out of memory");
    skip_ws(R);
    if (R->p < R->e && *R->p == close) { R->p++; return c; }
    for (;;) {
        tc_value *key = NULL;
        skip_ws(R);
        if (isdict) {
            if (R->p >= R->e || *R->p != '"') { tc_release(c); return jfail(R, "No string key for value in object"); }
            if (!(key = read_string(R))) { tc_release(c); return NULL; }
            skip_ws(R);
            if (R->p >= R->e || *R->p != ':') { tc_release(key); tc_release(c); return jfail(R, "No value for key in object"); }
            R->p++;
        }
        tc_value *v = read_value(R, depth + 1);
        if (!v) { tc_release(key); tc_release(c); return NULL; }
        int r = isdict ? tc_dict_set(c, key, v) : tc_array_append(c, v);
        tc_release(key);
        tc_release(v);
        if (r) { tc_release(c); return jfail(R, "Out of memory"); }
        skip_ws(R);
        if (R->p < R->e && *R->p == ',') { R->p++; continue; }
        if (R->p < R->e && *R->p == close) { R->p++; return c; }
        tc_release(c);
        return jfail(R, isdict ? "Badly formed object" : "Badly formed array");
    }
}

static int lit(jr *R, const char *w) {
    size_t l = strlen(w);
    if ((size_t)(R->e - R->p) < l || memcmp(R->p, w, l)) return 0;
    R->p += l;
    return 1;
}

static tc_value *read_value(jr *R, int depth) {
    skip_ws(R);
    if (R->p >= R->e) return jfail(R, "Unexpected end of file during JSON parse");
    switch (*R->p) {
    case '{': case '[': return read_container(R, depth);
    case '"': return read_string(R);
    case 't': if (lit(R, "true")) return tc_bool(1); break;
    case 'f': if (lit(R, "false")) return tc_bool(0); break;
    case 'n': if (lit(R, "null")) return tc_null(); break;
    default:
        if (*R->p == '-' || (*R->p >= '0' && *R->p <= '9')) return read_number(R);
    }
    return jfail(R, "Invalid value");
}

/* Transcode UTF-16/32 input (detected by BOM or zero-byte pattern, as
 * NSJSONSerialization does) to UTF-8. Returns malloc'd buffer or NULL. */
static uint8_t *to_utf8(const uint8_t *p, size_t n, int unit, int be, size_t *out_n, tc_error *err) {
    uint8_t *o = malloc(n * 2 + 1);
    size_t k = 0;
    if (!o) { tc_seterr(err, TC_ERR_NOMEM, "out of memory"); return NULL; }
    for (size_t i = 0; i + (size_t)unit <= n;) {
        uint32_t c = 0;
        for (int b = 0; b < unit; b++) c |= (uint32_t)p[i + (size_t)b] << (be ? 8 * (unit - 1 - b) : 8 * b);
        i += (size_t)unit;
        if (unit == 2 && c >= 0xd800 && c <= 0xdbff) {
            uint32_t lo = 0;
            if (i + 2 <= n) lo = be ? (uint32_t)(p[i] << 8 | p[i + 1]) : (uint32_t)(p[i + 1] << 8 | p[i]);
            if (lo < 0xdc00 || lo > 0xdfff) goto bad;
            i += 2;
            c = 0x10000 + ((c - 0xd800) << 10) + (lo - 0xdc00);
        }
        if ((c >= 0xd800 && c <= 0xdfff) || c > 0x10ffff) goto bad;
        k += tc_utf8_encode(c, o + k);
    }
    if (n % (size_t)unit) goto bad;
    *out_n = k;
    return o;
bad:
    free(o);
    tc_seterr(err, TC_ERR_PLIST_READ_CORRUPT, "Unable to convert data to a string using the detected encoding.");
    return NULL;
}

tc_value *tc_json_read(const uint8_t *p, size_t n, unsigned opts, tc_error *err) {
    if (err) err->code = 0;
    if (opts & TC_JSON_READ_JSON5) { tc_unsupported("json5", err); return NULL; }
    if (opts & TC_JSON_READ_TOP_DICT) { tc_unsupported("json_top_dict_assumed", err); return NULL; }
    uint8_t *conv = NULL;
    int unit = 1, be = 0;
    size_t skip = 0;
    if (n >= 4 && !memcmp(p, "\0\0\xfe\xff", 4)) { unit = 4; be = 1; skip = 4; }
    else if (n >= 4 && !memcmp(p, "\xff\xfe\0\0", 4)) { unit = 4; skip = 4; }
    else if (n >= 3 && !memcmp(p, "\xef\xbb\xbf", 3)) skip = 3;
    else if (n >= 2 && !memcmp(p, "\xfe\xff", 2)) { unit = 2; be = 1; skip = 2; }
    else if (n >= 2 && !memcmp(p, "\xff\xfe", 2)) { unit = 2; skip = 2; }
    else if (n >= 4 && !p[0] && !p[1] && !p[2]) { unit = 4; be = 1; }
    else if (n >= 4 && !p[1] && !p[2] && !p[3]) unit = 4;
    else if (n >= 2 && !p[0]) { unit = 2; be = 1; }
    else if (n >= 2 && !p[1]) unit = 2;
    p += skip;
    n -= skip;
    if (unit > 1) {
        if (!(conv = to_utf8(p, n, unit, be, &n, err))) return NULL;
        p = conv;
    }
    jr R = {p, p, p + n, opts, err};
    tc_value *v = NULL;
    skip_ws(&R);
    if (R.p >= R.e) jfail(&R, "Unexpected end of file during JSON parse");
    else if (!(opts & TC_JSON_READ_FRAGMENTS) && *R.p != '{' && *R.p != '[')
        jfail(&R, "JSON text did not start with array or object and option to allow fragments not set");
    else if ((v = read_value(&R, 0))) {
        skip_ws(&R);
        if (R.p < R.e) {
            tc_release(v);
            v = jfail(&R, "Garbage at end");
        }
    }
    free(conv);
    return v;
}
