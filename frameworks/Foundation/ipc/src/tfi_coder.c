/* Tirol N08: values, wire v0 codec, class sets and secure decoding. Apache-2.0. */
#include "tfi_internal.h"

#include <inttypes.h>
#include <math.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---- values ----------------------------------------------------------------- */

static tfi_val *mk(tfi_kind k) {
    tfi_val *v = tfi_xcalloc(1, sizeof *v);
    v->kind = k;
    return v;
}

tfi_val *tfi_nil(void) { return mk(TFI_V_NIL); }
tfi_val *tfi_null(void) { return mk(TFI_V_NULL); }
tfi_val *tfi_bool(bool b) { tfi_val *v = mk(TFI_V_BOOL); v->u.b = b; return v; }
tfi_val *tfi_int(int64_t i) { tfi_val *v = mk(TFI_V_INT); v->u.i = i; return v; }
tfi_val *tfi_double(double d) { tfi_val *v = mk(TFI_V_DOUBLE); v->u.d = d; return v; }
tfi_val *tfi_number_int(int64_t i) { tfi_val *v = mk(TFI_V_NUMBER_INT); v->u.i = i; return v; }
tfi_val *tfi_number_double(double d) { tfi_val *v = mk(TFI_V_NUMBER_DOUBLE); v->u.d = d; return v; }
tfi_val *tfi_date(double t) { tfi_val *v = mk(TFI_V_DATE); v->u.d = t; return v; }

static tfi_val *bytes_val(tfi_kind k, const void *p, size_t n) {
    tfi_val *v = mk(k);
    v->u.str.s = tfi_xmalloc(n + 1);
    if (n) memcpy(v->u.str.s, p, n);
    v->u.str.s[n] = 0;
    v->u.str.n = n;
    return v;
}
tfi_val *tfi_string(const char *s) { return bytes_val(TFI_V_STRING, s, strlen(s)); }
tfi_val *tfi_data_val(const void *p, size_t n) { return bytes_val(TFI_V_DATA, p, n); }

tfi_val *tfi_array(size_t n, tfi_val *const *items) {
    tfi_val *v = mk(TFI_V_ARRAY);
    v->u.arr.items = tfi_xcalloc(n, sizeof(tfi_val *));
    for (size_t i = 0; i < n; i++) v->u.arr.items[i] = items[i];
    v->u.arr.n = n;
    return v;
}

tfi_val *tfi_dict(size_t n, tfi_val *const *keys, tfi_val *const *vals) {
    tfi_val *v = mk(TFI_V_DICT);
    v->u.arr.items = tfi_xcalloc(2 * n, sizeof(tfi_val *));
    for (size_t i = 0; i < n; i++) {
        v->u.arr.items[2 * i] = keys[i];
        v->u.arr.items[2 * i + 1] = vals[i];
    }
    v->u.arr.n = 2 * n;
    return v;
}

tfi_val *tfi_object(const char *cls, size_t n, const char *const *keys, tfi_val *const *vals) {
    tfi_val *v = mk(TFI_V_OBJECT);
    v->u.obj.cls = tfi_xstrdup(cls);
    v->u.obj.keys = tfi_xcalloc(n, sizeof(char *));
    v->u.obj.vals = tfi_xcalloc(n, sizeof(tfi_val *));
    for (size_t i = 0; i < n; i++) {
        v->u.obj.keys[i] = tfi_xstrdup(keys[i]);
        v->u.obj.vals[i] = vals[i];
    }
    v->u.obj.n = n;
    return v;
}

void tfi_val_free(tfi_val *v) {
    if (!v) return;
    switch (v->kind) {
    case TFI_V_STRING:
    case TFI_V_DATA:
        free(v->u.str.s);
        break;
    case TFI_V_ARRAY:
    case TFI_V_DICT:
        for (size_t i = 0; i < v->u.arr.n; i++) tfi_val_free(v->u.arr.items[i]);
        free(v->u.arr.items);
        break;
    case TFI_V_OBJECT:
        for (size_t i = 0; i < v->u.obj.n; i++) {
            free(v->u.obj.keys[i]);
            tfi_val_free(v->u.obj.vals[i]);
        }
        free(v->u.obj.keys);
        free(v->u.obj.vals);
        free(v->u.obj.cls);
        break;
    default:
        break;
    }
    free(v);
}

tfi_val *tfi_val_copy(const tfi_val *v) {
    if (!v) return NULL;
    tfi_val *c;
    switch (v->kind) {
    case TFI_V_STRING:
    case TFI_V_DATA:
        return bytes_val(v->kind, v->u.str.s, v->u.str.n);
    case TFI_V_ARRAY:
    case TFI_V_DICT:
        c = mk(v->kind);
        c->u.arr.items = tfi_xcalloc(v->u.arr.n, sizeof(tfi_val *));
        c->u.arr.n = v->u.arr.n;
        for (size_t i = 0; i < v->u.arr.n; i++) c->u.arr.items[i] = tfi_val_copy(v->u.arr.items[i]);
        return c;
    case TFI_V_OBJECT: {
        tfi_val **vals = tfi_xcalloc(v->u.obj.n, sizeof(tfi_val *));
        for (size_t i = 0; i < v->u.obj.n; i++) vals[i] = tfi_val_copy(v->u.obj.vals[i]);
        c = tfi_object(v->u.obj.cls, v->u.obj.n, (const char *const *)v->u.obj.keys, vals);
        free(vals);
        return c;
    }
    default:
        c = mk(v->kind);
        c->u = v->u;
        return c;
    }
}

bool tfi_val_equal(const tfi_val *a, const tfi_val *b) {
    if (!a || !b) return a == b;
    if (a->kind != b->kind) return false;
    switch (a->kind) {
    case TFI_V_NIL:
    case TFI_V_NULL:
        return true;
    case TFI_V_BOOL:
        return a->u.b == b->u.b;
    case TFI_V_INT:
    case TFI_V_NUMBER_INT:
        return a->u.i == b->u.i;
    case TFI_V_DOUBLE:
    case TFI_V_NUMBER_DOUBLE:
    case TFI_V_DATE:
        return memcmp(&a->u.d, &b->u.d, sizeof(double)) == 0;
    case TFI_V_STRING:
    case TFI_V_DATA:
        return a->u.str.n == b->u.str.n && memcmp(a->u.str.s, b->u.str.s, a->u.str.n) == 0;
    case TFI_V_ARRAY:
    case TFI_V_DICT:
        if (a->u.arr.n != b->u.arr.n) return false;
        for (size_t i = 0; i < a->u.arr.n; i++)
            if (!tfi_val_equal(a->u.arr.items[i], b->u.arr.items[i])) return false;
        return true;
    case TFI_V_OBJECT:
        if (strcmp(a->u.obj.cls, b->u.obj.cls) || a->u.obj.n != b->u.obj.n) return false;
        for (size_t i = 0; i < a->u.obj.n; i++)
            if (strcmp(a->u.obj.keys[i], b->u.obj.keys[i]) ||
                !tfi_val_equal(a->u.obj.vals[i], b->u.obj.vals[i]))
                return false;
        return true;
    }
    return false;
}

const char *tfi_val_class(const tfi_val *v) {
    if (!v) return NULL;
    switch (v->kind) {
    case TFI_V_STRING: return "NSString";
    case TFI_V_DATA: return "NSData";
    case TFI_V_NUMBER_INT:
    case TFI_V_NUMBER_DOUBLE: return "NSNumber";
    case TFI_V_DATE: return "NSDate";
    case TFI_V_NULL: return "NSNull";
    case TFI_V_ARRAY: return "NSArray";
    case TFI_V_DICT: return "NSDictionary";
    case TFI_V_OBJECT: return v->u.obj.cls;
    default: return NULL;
    }
}

bool tfi_val_is_plist(const tfi_val *v) {
    if (!v) return false;
    switch (v->kind) {
    case TFI_V_STRING:
    case TFI_V_DATA:
    case TFI_V_NUMBER_INT:
    case TFI_V_NUMBER_DOUBLE:
    case TFI_V_DATE:
        return true;
    case TFI_V_ARRAY:
        for (size_t i = 0; i < v->u.arr.n; i++)
            if (!tfi_val_is_plist(v->u.arr.items[i])) return false;
        return true;
    case TFI_V_DICT:
        for (size_t i = 0; i < v->u.arr.n; i += 2)
            if (v->u.arr.items[i]->kind != TFI_V_STRING || !tfi_val_is_plist(v->u.arr.items[i + 1]))
                return false;
        return true;
    default:
        return false;
    }
}

/* ---- describe ------------------------------------------------------------- */

static void put(tfi_data *b, const char *fmt, ...) __attribute__((format(printf, 2, 3)));
static void put(tfi_data *b, const char *fmt, ...) {
    char tmp[64];
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(tmp, sizeof tmp, fmt, ap);
    va_end(ap);
    if (n > 0) tfi_buf_put(b, tmp, (size_t)n < sizeof tmp ? (size_t)n : sizeof tmp - 1);
}

static void describe(const tfi_val *v, tfi_data *b) {
    switch (v->kind) {
    case TFI_V_NIL: put(b, "nil"); break;
    case TFI_V_NULL: put(b, "null"); break;
    case TFI_V_BOOL: put(b, "%s", v->u.b ? "YES" : "NO"); break;
    case TFI_V_INT: put(b, "%" PRId64, v->u.i); break;
    case TFI_V_DOUBLE: put(b, "%.17g", v->u.d); break;
    case TFI_V_NUMBER_INT: put(b, "@(%" PRId64 ")", v->u.i); break;
    case TFI_V_NUMBER_DOUBLE: put(b, "@(%.17g)", v->u.d); break;
    case TFI_V_DATE: put(b, "date(%.17g)", v->u.d); break;
    case TFI_V_STRING:
        put(b, "@\"");
        for (size_t i = 0; i < v->u.str.n; i++) {
            unsigned char c = (unsigned char)v->u.str.s[i];
            if (c == '"' || c == '\\') put(b, "\\%c", c);
            else if (c < 0x20 || c == 0x7f) put(b, "\\x%02x", c);
            else tfi_buf_put(b, &c, 1);
        }
        put(b, "\"");
        break;
    case TFI_V_DATA:
        put(b, "<");
        for (size_t i = 0; i < v->u.str.n; i++) put(b, "%02x", (unsigned char)v->u.str.s[i]);
        put(b, ">");
        break;
    case TFI_V_ARRAY:
        put(b, "[");
        for (size_t i = 0; i < v->u.arr.n; i++) {
            if (i) put(b, ", ");
            describe(v->u.arr.items[i], b);
        }
        put(b, "]");
        break;
    case TFI_V_DICT:
        put(b, "{");
        for (size_t i = 0; i < v->u.arr.n; i += 2) {
            if (i) put(b, ", ");
            describe(v->u.arr.items[i], b);
            put(b, ": ");
            describe(v->u.arr.items[i + 1], b);
        }
        put(b, "}");
        break;
    case TFI_V_OBJECT:
        tfi_buf_put(b, "<", 1);
        tfi_buf_put(b, v->u.obj.cls, strlen(v->u.obj.cls));
        for (size_t i = 0; i < v->u.obj.n; i++) {
            tfi_buf_put(b, " ", 1);
            tfi_buf_put(b, v->u.obj.keys[i], strlen(v->u.obj.keys[i]));
            tfi_buf_put(b, "=", 1);
            describe(v->u.obj.vals[i], b);
        }
        tfi_buf_put(b, ">", 1);
        break;
    }
}

char *tfi_val_describe(const tfi_val *v) {
    tfi_data b = {0};
    if (v) describe(v, &b);
    else put(&b, "nil");
    return (char *)b.bytes;
}

/* ---- wire v0 -------------------------------------------------------------- */
/* One value: u8 tag (= tfi_kind) then
 *   BOOL u8 0|1 · INT, NUMBER_INT u64 (two's complement) · DOUBLE, NUMBER_DOUBLE,
 *   DATE u64 (IEEE-754 bits) · STRING, DATA u32 length + bytes (STRING valid UTF-8)
 *   ARRAY u32 count + values · DICT u32 pair count + key, value... (no nil inside)
 *   OBJECT u32-length class name, u32 field count, then (u32-length key, value)...
 * All integers little-endian. */

static bool enc(const tfi_val *v, tfi_data *b, int depth) {
    if (depth > TFI_MAX_DEPTH) return false;
    if (!tfi_buf_u8(b, (uint8_t)v->kind)) return false;
    uint64_t bits;
    switch (v->kind) {
    case TFI_V_NIL:
    case TFI_V_NULL:
        return true;
    case TFI_V_BOOL:
        return tfi_buf_u8(b, v->u.b ? 1 : 0);
    case TFI_V_INT:
    case TFI_V_NUMBER_INT:
        return tfi_buf_u64(b, (uint64_t)v->u.i);
    case TFI_V_DOUBLE:
    case TFI_V_NUMBER_DOUBLE:
    case TFI_V_DATE:
        memcpy(&bits, &v->u.d, 8);
        return tfi_buf_u64(b, bits);
    case TFI_V_STRING:
    case TFI_V_DATA:
        return v->u.str.n <= UINT32_MAX && tfi_buf_u32(b, (uint32_t)v->u.str.n) &&
               tfi_buf_put(b, v->u.str.s, v->u.str.n);
    case TFI_V_ARRAY:
    case TFI_V_DICT: {
        size_t n = v->kind == TFI_V_DICT ? v->u.arr.n / 2 : v->u.arr.n;
        if (n > UINT32_MAX || !tfi_buf_u32(b, (uint32_t)n)) return false;
        for (size_t i = 0; i < v->u.arr.n; i++) {
            if (v->u.arr.items[i]->kind == TFI_V_NIL) return false;
            if (!enc(v->u.arr.items[i], b, depth + 1)) return false;
        }
        return true;
    }
    case TFI_V_OBJECT:
        if (!tfi_buf_str(b, v->u.obj.cls) || v->u.obj.n > UINT32_MAX ||
            !tfi_buf_u32(b, (uint32_t)v->u.obj.n))
            return false;
        for (size_t i = 0; i < v->u.obj.n; i++)
            if (!tfi_buf_str(b, v->u.obj.keys[i]) || !enc(v->u.obj.vals[i], b, depth + 1)) return false;
        return true;
    }
    return false;
}

bool tfi_val_encode(const tfi_val *v, tfi_data *buf) {
    size_t mark = buf->len;
    if (v && enc(v, buf, 0)) return true;
    buf->len = mark;
    return false;
}

static bool utf8_ok(const uint8_t *s, size_t n) {
    size_t i = 0;
    while (i < n) {
        uint8_t c = s[i];
        size_t k;
        uint32_t cp;
        if (c < 0x80) { i++; continue; }
        else if ((c & 0xe0) == 0xc0) { k = 1; cp = c & 0x1f; }
        else if ((c & 0xf0) == 0xe0) { k = 2; cp = c & 0x0f; }
        else if ((c & 0xf8) == 0xf0) { k = 3; cp = c & 0x07; }
        else return false;
        if (n - i - 1 < k) return false;
        for (size_t j = 1; j <= k; j++) {
            if ((s[i + j] & 0xc0) != 0x80) return false;
            cp = cp << 6 | (s[i + j] & 0x3f);
        }
        static const uint32_t min[4] = {0, 0x80, 0x800, 0x10000};
        if (cp < min[k] || cp > 0x10ffff || (cp >= 0xd800 && cp <= 0xdfff)) return false;
        i += k + 1;
    }
    return true;
}

static tfi_val *dec(tfi_rd *r, int depth) {
    if (depth > TFI_MAX_DEPTH) return NULL;
    uint8_t tag;
    if (!tfi_rd_u8(r, &tag)) return NULL;
    uint64_t x;
    uint32_t n;
    tfi_val *v;
    switch (tag) {
    case TFI_V_NIL:
    case TFI_V_NULL:
        return mk((tfi_kind)tag);
    case TFI_V_BOOL: {
        uint8_t b;
        if (!tfi_rd_u8(r, &b) || b > 1) return NULL;
        return tfi_bool(b);
    }
    case TFI_V_INT:
    case TFI_V_NUMBER_INT:
        if (!tfi_rd_u64(r, &x)) return NULL;
        v = mk((tfi_kind)tag);
        v->u.i = (int64_t)x;
        return v;
    case TFI_V_DOUBLE:
    case TFI_V_NUMBER_DOUBLE:
    case TFI_V_DATE:
        if (!tfi_rd_u64(r, &x)) return NULL;
        v = mk((tfi_kind)tag);
        memcpy(&v->u.d, &x, 8);
        return v;
    case TFI_V_STRING:
    case TFI_V_DATA:
        if (!tfi_rd_u32(r, &n) || r->len - r->off < n) return NULL;
        if (tag == TFI_V_STRING && !utf8_ok(r->p + r->off, n)) return NULL;
        v = bytes_val((tfi_kind)tag, r->p + r->off, n);
        r->off += n;
        return v;
    case TFI_V_ARRAY:
    case TFI_V_DICT: {
        if (!tfi_rd_u32(r, &n)) return NULL;
        size_t items = tag == TFI_V_DICT ? 2 * (size_t)n : n;
        /* Every value takes at least one byte: bound the count before allocating. */
        if (items > r->len - r->off) return NULL;
        v = mk((tfi_kind)tag);
        v->u.arr.items = tfi_xcalloc(items, sizeof(tfi_val *));
        for (size_t i = 0; i < items; i++) {
            tfi_val *e = dec(r, depth + 1);
            if (!e || e->kind == TFI_V_NIL || e->kind <= TFI_V_DOUBLE) {
                tfi_val_free(e);
                tfi_val_free(v);
                return NULL;
            }
            v->u.arr.items[v->u.arr.n++] = e;
        }
        return v;
    }
    case TFI_V_OBJECT: {
        char *cls;
        if (!tfi_rd_str(r, &cls)) return NULL;
        if (!*cls || !tfi_rd_u32(r, &n) || n > (r->len - r->off) / 5) {
            free(cls);
            return NULL;
        }
        v = mk(TFI_V_OBJECT);
        v->u.obj.cls = cls;
        v->u.obj.keys = tfi_xcalloc(n, sizeof(char *));
        v->u.obj.vals = tfi_xcalloc(n, sizeof(tfi_val *));
        for (uint32_t i = 0; i < n; i++) {
            char *k;
            if (!tfi_rd_str(r, &k)) {
                tfi_val_free(v);
                return NULL;
            }
            tfi_val *e = dec(r, depth + 1);
            if (!e || (e->kind >= TFI_V_BOOL && e->kind <= TFI_V_DOUBLE)) {
                free(k);
                tfi_val_free(e);
                tfi_val_free(v);
                return NULL;
            }
            v->u.obj.keys[i] = k;
            v->u.obj.vals[i] = e;
            v->u.obj.n++;
        }
        return v;
    }
    default:
        return NULL;
    }
}

tfi_val *tfi_val_decode(const uint8_t *bytes, size_t len, size_t *used) {
    if (len > TFI_MAX_MESSAGE) return NULL;
    tfi_rd r = {bytes, len, 0};
    tfi_val *v = dec(&r, 0);
    if (v && used) *used = r.off;
    return v;
}

/* ---- messages ------------------------------------------------------------- */

static const uint8_t magic[4] = {'T', 'F', 'X', '0'};

bool tfi_msg_encode(const tfi_msg *m, tfi_data *out) {
    out->bytes = NULL;
    out->len = 0;
    bool ok = tfi_buf_put(out, magic, 4) && tfi_buf_u8(out, m->kind) && tfi_buf_u64(out, m->seq);
    if (ok && m->kind == TFI_MSG_INVOKE) ok = tfi_buf_str(out, m->sel) && tfi_buf_u8(out, m->wants_reply);
    ok = ok && m->argc <= TFI_MAX_ARGS && tfi_buf_u32(out, (uint32_t)m->argc);
    for (size_t i = 0; ok && i < m->argc; i++) ok = tfi_val_encode(m->args[i], out);
    if (!ok) tfi_data_free(out);
    return ok;
}

void tfi_msg_clear(tfi_msg *m) {
    free(m->sel);
    for (size_t i = 0; i < m->argc; i++) tfi_val_free(m->args[i]);
    free(m->args);
    memset(m, 0, sizeof *m);
}

bool tfi_msg_decode(const uint8_t *b, size_t n, tfi_msg *m) {
    memset(m, 0, sizeof *m);
    if (n > TFI_MAX_MESSAGE || n < 4 || memcmp(b, magic, 4)) return false;
    tfi_rd r = {b, n, 4};
    uint32_t argc;
    uint8_t wants = 0;
    if (!tfi_rd_u8(&r, &m->kind) || !tfi_rd_u64(&r, &m->seq)) goto bad;
    if (m->kind == TFI_MSG_INVOKE) {
        if (!tfi_rd_str(&r, &m->sel) || !*m->sel || !tfi_rd_u8(&r, &wants) || wants > 1) goto bad;
        m->wants_reply = wants;
    } else if (m->kind != TFI_MSG_REPLY) {
        goto bad;
    }
    if (!tfi_rd_u32(&r, &argc) || argc > TFI_MAX_ARGS) goto bad;
    m->args = tfi_xcalloc(argc, sizeof(tfi_val *));
    for (uint32_t i = 0; i < argc; i++) {
        tfi_rd sub = {r.p + r.off, r.len - r.off, 0};
        tfi_val *v = dec(&sub, 0);
        if (!v) goto bad;
        r.off += sub.off;
        m->args[m->argc++] = v;
    }
    if (r.off != r.len) goto bad;   /* trailing bytes */
    return true;
bad:
    tfi_msg_clear(m);
    return false;
}

/* ---- class sets and the class table -------------------------------------- */

tfi_classes tfi_classes_of(const char *first, ...) {
    tfi_classes c = {0};
    va_list ap;
    va_start(ap, first);
    for (const char *s = first; s; s = va_arg(ap, const char *))
        if (c.n < TFI_MAX_CLASSES && !tfi_classes_has(&c, s)) c.names[c.n++] = s;
    va_end(ap);
    return c;
}

bool tfi_classes_has(const tfi_classes *c, const char *name) {
    for (size_t i = 0; i < c->n; i++)
        if (strcmp(c->names[i], name) == 0) return true;
    return false;
}

#define MAX_REG 32
static pthread_mutex_t reg_mu = PTHREAD_MUTEX_INITIALIZER;
static tfi_class_desc reg[MAX_REG];
static size_t nreg;

/* Built-in classes: each supports secure coding; none has registered subclasses. */
static const char *const builtins[] = {"NSString", "NSData", "NSNumber", "NSDate",
                                       "NSNull", "NSArray", "NSDictionary"};

static bool is_builtin(const char *name) {
    for (size_t i = 0; i < sizeof builtins / sizeof *builtins; i++)
        if (strcmp(builtins[i], name) == 0) return true;
    return false;
}

bool tfi_class_register(const tfi_class_desc *d) {
    if (!d || !d->name || is_builtin(d->name) || d->nfields > TFI_MAX_FIELDS) return false;
    pthread_mutex_lock(&reg_mu);
    size_t i = 0;
    while (i < nreg && strcmp(reg[i].name, d->name)) i++;
    bool ok = i < MAX_REG;
    if (ok) {
        reg[i] = *d;
        if (i == nreg) nreg++;
    }
    pthread_mutex_unlock(&reg_mu);
    return ok;
}

void tfi_class_reset(void) {
    pthread_mutex_lock(&reg_mu);
    nreg = 0;
    pthread_mutex_unlock(&reg_mu);
}

/* Caller holds reg_mu. */
static const tfi_class_desc *lookup(const char *name) {
    for (size_t i = 0; i < nreg; i++)
        if (strcmp(reg[i].name, name) == 0) return &reg[i];
    return NULL;
}

/* isKindOfClass against the set, walking registered superclasses. */
static bool admitted(const char *cls, const tfi_classes *allowed) {
    for (int hops = 0; cls && hops < MAX_REG + 1; hops++) {
        if (tfi_classes_has(allowed, cls)) return true;
        const tfi_class_desc *d = lookup(cls);
        cls = d ? d->superclass : NULL;
    }
    return false;
}

static void set_text(const tfi_classes *c, char *out, size_t len) {
    size_t o = 0;
    o += (size_t)snprintf(out + o, len - o, "{");
    for (size_t i = 0; i < c->n && o < len; i++)
        o += (size_t)snprintf(out + o, len - o, "%s%s", i ? ", " : "", c->names[i]);
    if (o < len) snprintf(out + o, len - o, "}");
}

static bool check(const tfi_val *v, const tfi_classes *allowed, char *why, size_t wl, int depth) {
    if (depth > TFI_MAX_DEPTH) {
        snprintf(why, wl, "nesting deeper than %d", TFI_MAX_DEPTH);
        return false;
    }
    if (v->kind <= TFI_V_DOUBLE) return true;   /* nil and scalars carry no class */
    const char *cls = tfi_val_class(v);
    if (!admitted(cls, allowed)) {
        char set[160];
        set_text(allowed, set, sizeof set);
        snprintf(why, wl, "value of class '%s' is not in the allowed set %s", cls, set);
        return false;
    }
    switch (v->kind) {
    case TFI_V_ARRAY:
    case TFI_V_DICT:
        for (size_t i = 0; i < v->u.arr.n; i++)
            if (!check(v->u.arr.items[i], allowed, why, wl, depth + 1)) return false;
        return true;
    case TFI_V_OBJECT: {
        const tfi_class_desc *d = lookup(cls);
        if (!d) {
            snprintf(why, wl, "class '%s' is not loaded", cls);
            return false;
        }
        if (!d->supports_secure_coding) {
            snprintf(why, wl, "class '%s' does not adopt NSSecureCoding", cls);
            return false;
        }
        /* -initWithCoder: reads only its own keys; each with its own set. */
        for (size_t f = 0; f < d->nfields; f++)
            for (size_t i = 0; i < v->u.obj.n; i++)
                if (strcmp(v->u.obj.keys[i], d->field_keys[f]) == 0 &&
                    !check(v->u.obj.vals[i], &d->field_classes[f], why, wl, depth + 1))
                    return false;
        return true;
    }
    default:
        return true;
    }
}

bool tfi_secure_check(const tfi_val *v, const tfi_classes *allowed, char *why, size_t whylen) {
    char scratch[8];
    if (!why || !whylen) {
        why = scratch;
        whylen = sizeof scratch;
    }
    why[0] = 0;
    pthread_mutex_lock(&reg_mu);
    bool ok = v && check(v, allowed, why, whylen, 0);
    pthread_mutex_unlock(&reg_mu);
    return ok;
}
