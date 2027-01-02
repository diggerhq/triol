/*
 * XML property list (v1.0) reader and writer. Original code.
 *
 * Writer output follows CF's XML writer (read as data in swift-corelibs-
 * foundation CFPropertyList.c, Apache-2.0): fixed prolog and DOCTYPE, one tab
 * per nesting level with the root at level 0, dictionary keys sorted,
 * <dict/> and <array/> for empty containers, reals as %.17g with "nan",
 * "+infinity", "-infinity" and "0.0" special cases, dates truncated to whole
 * seconds in UTC, data as base64 lines of at most 76 - 8*indent characters at
 * the tag's indent, and only & < > escaped. UIDs are written as the keyed
 * archiver's {CF$UID: n} dictionary, and the reader turns that form back into
 * a UID, as CF does.
 */
#include "tc_internal.h"

#include <ctype.h>
#include <errno.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---------- calendar (proleptic Gregorian, UTC) ---------- */

static int64_t days_from_civil(int64_t y, int m, int d) {
    y -= m <= 2;
    int64_t era = (y >= 0 ? y : y - 399) / 400;
    int64_t yoe = y - era * 400;
    int64_t doy = (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1;
    int64_t doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    return era * 146097 + doe - 719468;
}

static void civil_from_days(int64_t z, int64_t *y, int *m, int *d) {
    z += 719468;
    int64_t era = (z >= 0 ? z : z - 146096) / 146097;
    int64_t doe = z - era * 146097;
    int64_t yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    int64_t doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    int64_t mp = (5 * doy + 2) / 153;
    *d = (int)(doy - (153 * mp + 2) / 5 + 1);
    *m = (int)(mp < 10 ? mp + 3 : mp - 9);
    *y = yoe + era * 400 + (*m <= 2);
}

/* 2001-01-01 is day 11323 after 1970-01-01. */
#define EPOCH2001_DAYS 11323

void tc_abs_to_gregorian(double t, int64_t *y, int *mo, int *d, int *h, int *mi, int *s) {
    double ft = floor(t);
    if (!(ft > -9.2e18 && ft < 9.2e18)) ft = 0;
    int64_t secs = (int64_t)ft;
    int64_t days = secs >= 0 ? secs / 86400 : -((-secs + 86399) / 86400);
    int64_t rem = secs - days * 86400;
    civil_from_days(days + EPOCH2001_DAYS, y, mo, d);
    *h = (int)(rem / 3600);
    *mi = (int)(rem / 60 % 60);
    *s = (int)(rem % 60);
}

int tc_gregorian_to_abs(int64_t y, int mo, int d, int h, int mi, int s, double *out) {
    if (mo < 1 || mo > 12 || d < 1 || d > 31 || h < 0 || h > 23 || mi < 0 || mi > 59 || s < 0 || s > 60) return -1;
    int64_t days = days_from_civil(y, mo, d) - EPOCH2001_DAYS;
    *out = (double)days * 86400.0 + h * 3600.0 + mi * 60.0 + s;
    return 0;
}

/* ---------- writer ---------- */

static int indent(tc_buf *b, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        if (tc_buf_putc(b, '\t')) return TC_ERR_NOMEM;
    return 0;
}

static int put_escaped(tc_buf *b, const tc_value *s) {
    const uint16_t *u = s->u.str.u;
    size_t n = s->u.str.n;
    int r = 0;
    for (size_t i = 0; i < n && !r; i++) {
        uint32_t cp = u[i];
        if (cp == '<') { r = tc_buf_puts(b, "&lt;"); continue; }
        if (cp == '>') { r = tc_buf_puts(b, "&gt;"); continue; }
        if (cp == '&') { r = tc_buf_puts(b, "&amp;"); continue; }
        if (cp >= 0xd800 && cp <= 0xdbff && i + 1 < n && u[i + 1] >= 0xdc00 && u[i + 1] <= 0xdfff) {
            cp = 0x10000 + ((cp - 0xd800) << 10) + (u[i + 1] - 0xdc00);
            i++;
        } else if (cp >= 0xd800 && cp <= 0xdfff) {
            cp = 0xfffd;
        }
        uint8_t t[4];
        r = tc_buf_put(b, t, tc_utf8_encode(cp, t));
    }
    return r;
}

static const char B64[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

static int put_base64_lines(tc_buf *b, const uint8_t *p, size_t n, unsigned ind) {
    if (ind > 8) ind = 8;
    size_t maxline = 76 - 8 * ind;
    char line[80];
    size_t pos = 0;
    for (size_t i = 0; i < n; i++) {
        switch (i % 3) {
        case 0: line[pos++] = B64[(p[i] >> 2) & 0x3f]; break;
        case 1: line[pos++] = B64[(((p[i - 1] << 8) | p[i]) >> 4) & 0x3f]; break;
        case 2:
            line[pos++] = B64[(((p[i - 1] << 8) | p[i]) >> 6) & 0x3f];
            line[pos++] = B64[p[i] & 0x3f];
            break;
        }
        if (pos >= maxline) {
            if (indent(b, ind) || tc_buf_put(b, line, pos) || tc_buf_putc(b, '\n')) return TC_ERR_NOMEM;
            pos = 0;
        }
    }
    if (n % 3 == 1) {
        line[pos++] = B64[(p[n - 1] << 4) & 0x30];
        line[pos++] = '=';
        line[pos++] = '=';
    } else if (n % 3 == 2) {
        line[pos++] = B64[(p[n - 1] << 2) & 0x3c];
        line[pos++] = '=';
    }
    if (pos) {
        if (indent(b, ind) || tc_buf_put(b, line, pos) || tc_buf_putc(b, '\n')) return TC_ERR_NOMEM;
    }
    return 0;
}

static void int128_to_dec(int64_t hi, uint64_t lo, char *out) {
    /* out must hold 41 bytes */
    int neg = hi < 0;
    uint64_t h = (uint64_t)hi, l = lo;
    if (neg) { /* two's complement negate */
        l = ~l + 1;
        h = ~h + (l == 0);
    }
    char tmp[41];
    int k = 0;
    do { /* divide (h:l) by 10 */
        uint64_t rh = h % 10, qh = h / 10;
        /* (rh * 2^64 + l) / 10 using 32-bit halves */
        uint64_t hi32 = (rh << 32) | (l >> 32);
        uint64_t q1 = hi32 / 10, r1 = hi32 % 10;
        uint64_t lo32 = (r1 << 32) | (l & 0xffffffffULL);
        uint64_t q2 = lo32 / 10, r2 = lo32 % 10;
        h = qh;
        l = (q1 << 32) | q2;
        tmp[k++] = (char)('0' + r2);
    } while (h || l);
    int o = 0;
    if (neg) out[o++] = '-';
    while (k) out[o++] = tmp[--k];
    out[o] = 0;
}

void tc_format_int(const tc_value *v, char *out) {
    int128_to_dec(v->u.i.hi, v->u.i.lo, out);
}

void tc_format_real_cf(double d, char *out, size_t n) {
    if (isnan(d)) snprintf(out, n, "nan");
    else if (isinf(d)) snprintf(out, n, d > 0 ? "+infinity" : "-infinity");
    else if (d == 0.0) snprintf(out, n, "0.0");
    else snprintf(out, n, "%.*g", 17, d);
}

static int key_cmp(const void *a, const void *b) {
    const tc_value *const *x = a, *const *y = b;
    return tc_string_compare(*x, *y);
}

static int xml_value(tc_buf *b, const tc_value *v, unsigned ind, int depth, tc_error *err) {
    int r = 0;
    if (depth > TC_MAX_DEPTH) {
        tc_seterr(err, TC_ERR_PLIST_WRITE_INVALID, "property list nested too deeply");
        return TC_ERR_PLIST_WRITE_INVALID;
    }
    if (indent(b, ind)) return TC_ERR_NOMEM;
    char num[64];
    switch (v->type) {
    case TC_STRING:
        if (tc_buf_puts(b, "<string>") || put_escaped(b, v) || tc_buf_puts(b, "</string>\n")) return TC_ERR_NOMEM;
        return 0;
    case TC_UID:
        snprintf(num, sizeof num, "%llu", (unsigned long long)v->u.uid);
        if (tc_buf_puts(b, "<dict>\n") || indent(b, ind + 1) || tc_buf_puts(b, "<key>CF$UID</key>\n") ||
            indent(b, ind + 1) || tc_buf_puts(b, "<integer>") || tc_buf_puts(b, num) ||
            tc_buf_puts(b, "</integer>\n") || indent(b, ind) || tc_buf_puts(b, "</dict>\n"))
            return TC_ERR_NOMEM;
        return 0;
    case TC_ARRAY:
        if (!v->u.arr.n) return tc_buf_puts(b, "<array/>\n");
        if (tc_buf_puts(b, "<array>\n")) return TC_ERR_NOMEM;
        for (size_t i = 0; i < v->u.arr.n; i++)
            if ((r = xml_value(b, v->u.arr.items[i], ind + 1, depth + 1, err))) return r;
        if (indent(b, ind) || tc_buf_puts(b, "</array>\n")) return TC_ERR_NOMEM;
        return 0;
    case TC_DICT: {
        size_t n = v->u.dict.n;
        if (!n) return tc_buf_puts(b, "<dict/>\n");
        for (size_t i = 0; i < n; i++)
            if (v->u.dict.keys[i]->type != TC_STRING) {
                tc_seterr(err, TC_ERR_PLIST_WRITE_INVALID, "dictionary key is not a string");
                return TC_ERR_PLIST_WRITE_INVALID;
            }
        const tc_value **keys = malloc(n * sizeof *keys);
        if (!keys) return TC_ERR_NOMEM;
        memcpy(keys, v->u.dict.keys, n * sizeof *keys);
        qsort(keys, n, sizeof *keys, key_cmp);
        r = tc_buf_puts(b, "<dict>\n");
        for (size_t i = 0; i < n && !r; i++) {
            r = indent(b, ind + 1) || tc_buf_puts(b, "<key>") || put_escaped(b, keys[i]) || tc_buf_puts(b, "</key>\n")
                    ? TC_ERR_NOMEM : 0;
            if (!r) r = xml_value(b, tc_dict_get(v, keys[i]), ind + 1, depth + 1, err);
        }
        free(keys);
        if (r) return r;
        if (indent(b, ind) || tc_buf_puts(b, "</dict>\n")) return TC_ERR_NOMEM;
        return 0;
    }
    case TC_DATA:
        if (tc_buf_puts(b, "<data>\n") || put_base64_lines(b, v->u.data.p, v->u.data.n, ind) || indent(b, ind) ||
            tc_buf_puts(b, "</data>\n"))
            return TC_ERR_NOMEM;
        return 0;
    case TC_DATE: {
        int64_t y;
        int mo, d, h, mi, s;
        tc_abs_to_gregorian(v->u.date, &y, &mo, &d, &h, &mi, &s);
        snprintf(num, sizeof num, "%04lld-%02d-%02dT%02d:%02d:%02dZ", (long long)y, mo, d, h, mi, s);
        if (tc_buf_puts(b, "<date>") || tc_buf_puts(b, num) || tc_buf_puts(b, "</date>\n")) return TC_ERR_NOMEM;
        return 0;
    }
    case TC_REAL:
        tc_format_real_cf(v->u.r.d, num, sizeof num);
        if (tc_buf_puts(b, "<real>") || tc_buf_puts(b, num) || tc_buf_puts(b, "</real>\n")) return TC_ERR_NOMEM;
        return 0;
    case TC_INT:
        tc_format_int(v, num);
        if (tc_buf_puts(b, "<integer>") || tc_buf_puts(b, num) || tc_buf_puts(b, "</integer>\n")) return TC_ERR_NOMEM;
        return 0;
    case TC_BOOL: return tc_buf_puts(b, v->u.b ? "<true/>\n" : "<false/>\n");
    default:
        tc_seterr(err, TC_ERR_PLIST_WRITE_INVALID, "NSNull is not a property list type");
        return TC_ERR_PLIST_WRITE_INVALID;
    }
}

int tc_xmlplist_write(const tc_value *root, tc_buf *out, tc_error *err) {
    int r = tc_buf_puts(out, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"
                             "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" "
                             "\"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n"
                             "<plist version=\"1.0\">\n");
    if (!r) r = xml_value(out, root, 0, 0, err);
    if (!r) r = tc_buf_puts(out, "</plist>\n");
    if (r == TC_ERR_NOMEM) tc_seterr(err, TC_ERR_NOMEM, "out of memory");
    return r;
}

int tc_plist_write(const tc_value *root, tc_plist_format fmt, tc_buf *out, tc_error *err) {
    if (fmt == TC_FORMAT_BINARY) return tc_bplist_write(root, TC_UNIQUE_CFEQUAL, out, err);
    if (fmt == TC_FORMAT_XML) return tc_xmlplist_write(root, out, err);
    return tc_unsupported("plist_write_openstep", err);
}

/* ---------- reader ---------- */

typedef struct {
    const char *p, *end;
    tc_error *err;
    const char *start;
} xr;

static int line_of(xr *X, const char *at) {
    int line = 1;
    for (const char *q = X->start; q < at && q < X->end; q++) line += *q == '\n';
    return line;
}

#define XFAIL(...) do { tc_seterr(X->err, TC_ERR_PLIST_READ_CORRUPT, __VA_ARGS__); return NULL; } while (0)

static void skip_ws(xr *X) {
    while (X->p < X->end && (*X->p == ' ' || *X->p == '\t' || *X->p == '\n' || *X->p == '\r')) X->p++;
}

static int starts(xr *X, const char *s) {
    size_t n = strlen(s);
    return (size_t)(X->end - X->p) >= n && !memcmp(X->p, s, n);
}

static int skip_past(xr *X, const char *s) {
    size_t n = strlen(s);
    for (const char *q = X->p; (size_t)(X->end - q) >= n; q++)
        if (!memcmp(q, s, n)) {
            X->p = q + n;
            return 1;
        }
    return 0;
}

/* Skips whitespace, comments and processing instructions. */
static int skip_misc(xr *X) {
    for (;;) {
        skip_ws(X);
        if (starts(X, "<!--")) {
            if (!skip_past(X, "-->")) return 0;
        } else if (starts(X, "<?")) {
            if (!skip_past(X, "?>")) return 0;
        } else {
            return 1;
        }
    }
}

/* Reads "<name ...>" or "<name .../>"; returns 1 and sets *empty. */
static int open_tag(xr *X, char *name, size_t cap, int *empty) {
    if (!skip_misc(X) || X->p >= X->end || *X->p != '<' || X->p + 1 >= X->end || X->p[1] == '/') return 0;
    X->p++;
    size_t k = 0;
    while (X->p < X->end && (isalnum((unsigned char)*X->p) || *X->p == '_')) {
        if (k + 1 >= cap) return 0;
        name[k++] = *X->p++;
    }
    name[k] = 0;
    if (!k) return 0;
    while (X->p < X->end && *X->p != '>') X->p++; /* attributes are ignored */
    if (X->p >= X->end) return 0;
    *empty = X->p[-1] == '/';
    X->p++;
    return 1;
}

static int close_tag(xr *X, const char *name) {
    if (!skip_misc(X)) return 0;
    size_t n = strlen(name);
    if ((size_t)(X->end - X->p) < n + 3 || memcmp(X->p, "</", 2) || memcmp(X->p + 2, name, n)) return 0;
    X->p += 2 + n;
    skip_ws(X);
    if (X->p >= X->end || *X->p != '>') return 0;
    X->p++;
    return 1;
}

/* Reads character data up to "</", decoding entities and CDATA, as UTF-8. */
static char *read_text(xr *X, size_t *len) {
    tc_buf b = {0};
    while (X->p < X->end) {
        if (starts(X, "<![CDATA[")) {
            X->p += 9;
            const char *s = X->p;
            if (!skip_past(X, "]]>")) goto bad;
            if (tc_buf_put(&b, s, (size_t)(X->p - 3 - s))) goto bad;
            continue;
        }
        if (starts(X, "<!--")) {
            if (!skip_past(X, "-->")) goto bad;
            continue;
        }
        if (*X->p == '<') break;
        if (*X->p == '&') {
            const char *semi = memchr(X->p, ';', (size_t)(X->end - X->p));
            if (!semi || semi - X->p > 12) goto bad;
            size_t el = (size_t)(semi - X->p - 1);
            const char *e = X->p + 1;
            uint32_t cp = 0;
            if (el == 2 && !memcmp(e, "lt", 2)) cp = '<';
            else if (el == 2 && !memcmp(e, "gt", 2)) cp = '>';
            else if (el == 3 && !memcmp(e, "amp", 3)) cp = '&';
            else if (el == 4 && !memcmp(e, "quot", 4)) cp = '"';
            else if (el == 4 && !memcmp(e, "apos", 4)) cp = '\'';
            else if (el >= 2 && e[0] == '#') {
                int hex = e[1] == 'x';
                for (size_t i = 1 + hex; i < el; i++) {
                    int c = e[i], dv;
                    if (c >= '0' && c <= '9') dv = c - '0';
                    else if (hex && c >= 'a' && c <= 'f') dv = c - 'a' + 10;
                    else if (hex && c >= 'A' && c <= 'F') dv = c - 'A' + 10;
                    else goto bad;
                    cp = cp * (hex ? 16 : 10) + (uint32_t)dv;
                    if (cp > 0x10ffff) goto bad;
                }
                if (el < 2u + hex || (cp >= 0xd800 && cp <= 0xdfff)) goto bad;
            } else goto bad;
            uint8_t t[4];
            if (tc_buf_put(&b, t, tc_utf8_encode(cp, t))) goto bad;
            X->p = semi + 1;
            continue;
        }
        if (tc_buf_putc(&b, (uint8_t)*X->p++)) goto bad;
    }
    if (tc_buf_putc(&b, 0)) goto bad;
    *len = b.n - 1;
    return (char *)b.p;
bad:
    tc_buf_free(&b);
    return NULL;
}

static tc_value *parse_int_text(const char *s) {
    while (*s == ' ' || *s == '\t' || *s == '\n' || *s == '\r') s++;
    int neg = 0;
    if (*s == '+' || *s == '-') neg = *s++ == '-';
    int base = 10;
    if (s[0] == '0' && (s[1] == 'x' || s[1] == 'X')) { base = 16; s += 2; }
    uint64_t v = 0;
    int digits = 0;
    for (; *s; s++) {
        int c = *s, dv;
        if (c >= '0' && c <= '9') dv = c - '0';
        else if (base == 16 && c >= 'a' && c <= 'f') dv = c - 'a' + 10;
        else if (base == 16 && c >= 'A' && c <= 'F') dv = c - 'A' + 10;
        else break;
        if (v > (UINT64_MAX - (uint64_t)dv) / (uint64_t)base) return NULL;
        v = v * (uint64_t)base + (uint64_t)dv;
        digits++;
    }
    while (*s == ' ' || *s == '\t' || *s == '\n' || *s == '\r') s++;
    if (!digits || *s) return NULL;
    if (neg) {
        if (v > (uint64_t)INT64_MAX + 1) return NULL;
        return tc_int(v == (uint64_t)INT64_MAX + 1 ? INT64_MIN : -(int64_t)v);
    }
    return tc_uint(v);
}

static tc_value *parse_real_text(const char *s) {
    while (isspace((unsigned char)*s)) s++;
    const char *t = s;
    int neg = 0;
    if (*t == '+' || *t == '-') neg = *t++ == '-';
    if (!strcasecmp(t, "nan")) return tc_real(NAN);
    if (!strcasecmp(t, "inf") || !strcasecmp(t, "infinity")) return tc_real(neg ? -INFINITY : INFINITY);
    char *e;
    errno = 0;
    double d = strtod(s, &e);
    while (isspace((unsigned char)*e)) e++;
    if (e == s || *e) return NULL;
    return tc_real(d);
}

static int b64val(int c) {
    const char *q = c ? strchr(B64, c) : NULL;
    return q ? (int)(q - B64) : -1;
}

static tc_value *parse_data_text(const char *s) {
    size_t n = strlen(s);
    uint8_t *o = malloc(n / 4 * 3 + 3);
    if (!o) return NULL;
    size_t k = 0;
    uint32_t acc = 0;
    int bits = 0, pad = 0;
    for (; *s; s++) {
        if (isspace((unsigned char)*s)) continue;
        if (*s == '=') { pad++; continue; }
        int v = b64val(*s);
        if (v < 0 || pad) { free(o); return NULL; }
        acc = (acc << 6) | (uint32_t)v;
        bits += 6;
        if (bits >= 8) {
            bits -= 8;
            o[k++] = (uint8_t)(acc >> bits);
        }
    }
    tc_value *d = tc_data(o, k);
    free(o);
    return d;
}

static tc_value *parse_date_text(const char *s) {
    long long y;
    int mo, d, h = 0, mi = 0, se = 0, n = 0;
    /* CF accepts truncated forms down to YYYY; full form is the common case */
    if (sscanf(s, "%lld-%2d-%2dT%2d:%2d:%2dZ%n", &y, &mo, &d, &h, &mi, &se, &n) == 6 && !s[n]) {
        double t;
        if (tc_gregorian_to_abs(y, mo, d, h, mi, se, &t)) return NULL;
        return tc_date(t);
    }
    return NULL;
}

static tc_value *parse_value(xr *X, int depth);

static tc_value *parse_text_elem(xr *X, const char *name, int empty, int kind) {
    char *txt;
    size_t len = 0;
    if (empty) {
        txt = calloc(1, 1);
    } else {
        txt = read_text(X, &len);
        if (!txt) XFAIL("bad character data in <%s> on line %d", name, line_of(X, X->p));
        if (!close_tag(X, name)) {
            free(txt);
            XFAIL("missing </%s> on line %d", name, line_of(X, X->p));
        }
    }
    if (!txt) return NULL;
    tc_value *v = NULL;
    switch (kind) {
    case 's': v = tc_string_utf8(txt, len); break;
    case 'i': v = parse_int_text(txt); break;
    case 'r': v = parse_real_text(txt); break;
    case 'd': v = parse_data_text(txt); break;
    case 't': v = parse_date_text(txt); break;
    }
    free(txt);
    if (!v) XFAIL("malformed <%s> value", name);
    return v;
}

static tc_value *parse_value(xr *X, int depth) {
    char name[16];
    int empty;
    if (depth > TC_MAX_DEPTH) XFAIL("nested too deeply");
    const char *at = X->p;
    if (!open_tag(X, name, sizeof name, &empty)) XFAIL("expected a value tag on line %d", line_of(X, at));
    if (!strcmp(name, "string") || !strcmp(name, "key")) return parse_text_elem(X, name, empty, 's');
    if (!strcmp(name, "integer")) return parse_text_elem(X, name, empty, 'i');
    if (!strcmp(name, "real")) return parse_text_elem(X, name, empty, 'r');
    if (!strcmp(name, "data")) return parse_text_elem(X, name, empty, 'd');
    if (!strcmp(name, "date")) return parse_text_elem(X, name, empty, 't');
    if (!strcmp(name, "true") || !strcmp(name, "false")) {
        if (!empty && !close_tag(X, name)) XFAIL("missing </%s>", name);
        return tc_bool(name[0] == 't');
    }
    if (!strcmp(name, "array")) {
        tc_value *a = tc_array();
        if (!a || empty) return a;
        for (;;) {
            if (!skip_misc(X)) { tc_release(a); XFAIL("unterminated comment"); }
            if (starts(X, "</")) break;
            tc_value *it = parse_value(X, depth + 1);
            if (!it || tc_array_append(a, it)) { tc_release(it); tc_release(a); return NULL; }
            tc_release(it);
        }
        if (!close_tag(X, "array")) { tc_release(a); XFAIL("missing </array>"); }
        return a;
    }
    if (!strcmp(name, "dict")) {
        tc_value *d = tc_dict();
        if (!d || empty) return d;
        for (;;) {
            if (!skip_misc(X)) { tc_release(d); XFAIL("unterminated comment"); }
            if (starts(X, "</")) break;
            char kn[16];
            int ke;
            const char *kat = X->p;
            if (!open_tag(X, kn, sizeof kn, &ke) || strcmp(kn, "key")) {
                tc_release(d);
                XFAIL("expected <key> on line %d", line_of(X, kat));
            }
            tc_value *k = parse_text_elem(X, "key", ke, 's');
            tc_value *v = k ? parse_value(X, depth + 1) : NULL;
            if (!k || !v || tc_dict_set(d, k, v)) { tc_release(k); tc_release(v); tc_release(d); return NULL; }
            tc_release(k);
            tc_release(v);
        }
        if (!close_tag(X, "dict")) { tc_release(d); XFAIL("missing </dict>"); }
        /* {CF$UID: integer} is a keyed-archiver UID */
        if (d->u.dict.n == 1 && tc_string_eq_cstr(d->u.dict.keys[0], "CF$UID") && d->u.dict.vals[0]->type == TC_INT &&
            !d->u.dict.vals[0]->u.i.is128 && d->u.dict.vals[0]->u.i.hi == 0 && d->u.dict.vals[0]->u.i.lo <= 0xffffffffULL) {
            tc_value *u = tc_uid(d->u.dict.vals[0]->u.i.lo);
            tc_release(d);
            return u;
        }
        return d;
    }
    XFAIL("Encountered unknown tag %s on line %d", name, line_of(X, at));
}

tc_value *tc_xmlplist_read(const uint8_t *p, size_t n, tc_error *err) {
    xr Xv = {(const char *)p, (const char *)p + n, err, (const char *)p}, *X = &Xv;
    if (n >= 3 && p[0] == 0xef && p[1] == 0xbb && p[2] == 0xbf) X->p += 3;
    if (!skip_misc(X)) XFAIL("unterminated prolog");
    if (starts(X, "<!DOCTYPE")) {
        if (!skip_past(X, ">")) XFAIL("unterminated DOCTYPE");
    }
    char name[16];
    int empty;
    const char *save = X->p;
    if (!skip_misc(X)) XFAIL("unterminated comment");
    if (!open_tag(X, name, sizeof name, &empty)) XFAIL("no root element");
    int wrapped = !strcmp(name, "plist");
    if (!wrapped) X->p = save;
    else if (empty) XFAIL("empty <plist/>");
    tc_value *v = parse_value(X, 0);
    if (!v) return NULL;
    if (wrapped && !close_tag(X, "plist")) {
        tc_release(v);
        XFAIL("missing </plist>");
    }
    if (!skip_misc(X) || X->p != X->end) {
        tc_release(v);
        XFAIL("junk after the property list");
    }
    return v;
}

tc_value *tc_plist_read(const uint8_t *p, size_t n, tc_plist_format *fmt, tc_error *err) {
    if (n >= 8 && !memcmp(p, "bplist", 6)) {
        if (fmt) *fmt = TC_FORMAT_BINARY;
        return tc_bplist_read(p, n, err);
    }
    size_t i = 0;
    if (n >= 3 && p[0] == 0xef && p[1] == 0xbb && p[2] == 0xbf) i = 3;
    while (i < n && (p[i] == ' ' || p[i] == '\t' || p[i] == '\n' || p[i] == '\r')) i++;
    if (i < n && p[i] == '<') {
        if (fmt) *fmt = TC_FORMAT_XML;
        return tc_xmlplist_read(p, n, err);
    }
    if (fmt) *fmt = TC_FORMAT_OPENSTEP;
    tc_unsupported("plist_read_openstep", err);
    return NULL;
}
