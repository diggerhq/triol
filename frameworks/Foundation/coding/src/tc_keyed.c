/* NSKeyedArchiver / NSKeyedUnarchiver / keyed NSCoder over a tc_runtime.
 * Original code. Archive layout ($version, $archiver, $top, $objects, class
 * dictionaries, UID references, "$" key escaping, generic "$n" keys) and the
 * secure-coding rules follow Apple's documentation and the behaviour of
 * swift-corelibs-foundation, read as data; see PROVENANCE.json. */
#include "tc_internal.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define ARCHIVE_VERSION 100000

typedef struct {
    tc_value *dict;      /* keys of the object being encoded / decoded */
    unsigned generic;    /* next $n key */
} ctx_t;

typedef struct {
    const tc_class *const *cls;
    size_t n;
} allow_t;

typedef struct {
    void *obj;           /* decoded object (cache owns +1) or in-progress self */
    int state;           /* 0 none, 1 in progress, 2 done */
} slot_t;

struct tc_coder {
    const tc_runtime *rt;
    int archiving, secure, finished;
    tc_error err;
    ctx_t *ctx;
    size_t nctx, capctx;
    /* archiver */
    tc_value **objs;
    size_t nobjs, capobjs;
    void **map_k;
    uint32_t *map_v;
    size_t map_cap, map_n;
    struct { const char *name; uint32_t uid; } *classes;
    size_t nclasses;
    tc_value *result;
    /* unarchiver */
    tc_value *plist, *objects;
    slot_t *slots;
    const tc_class **class_cache; /* per uid, resolved class dicts */
    allow_t *allow;
    size_t nallow, capallow;
    int depth;
};

/* ------------------------------------------------------------------ */
/* shared                                                             */

void tc_coder_fail(tc_coder *c, int code, const char *fmt, ...) {
    if (!c || c->err.code) return;
    c->err.code = code;
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(c->err.message, sizeof c->err.message, fmt, ap);
    va_end(ap);
}

const tc_error *tc_coder_error(const tc_coder *c) { return c->err.code ? &c->err : NULL; }
int tc_coder_requires_secure(const tc_coder *c) { return c->secure; }
void *tc_coder_ctx(const tc_coder *c) { return c->rt->ctx; }

int tc_class_is_subclass(const tc_class *cls, const tc_class *of) {
    for (; cls; cls = cls->super)
        if (cls == of || (of && cls->name && of->name && !strcmp(cls->name, of->name))) return 1;
    return 0;
}

static int push_ctx(tc_coder *c, tc_value *dict) {
    if (c->nctx == c->capctx) {
        size_t nc = c->capctx ? c->capctx * 2 : 16;
        ctx_t *n = realloc(c->ctx, nc * sizeof *n);
        if (!n) return -1;
        c->ctx = n;
        c->capctx = nc;
    }
    c->ctx[c->nctx].dict = tc_retain(dict);
    c->ctx[c->nctx].generic = 0;
    c->nctx++;
    return 0;
}

static void pop_ctx(tc_coder *c) {
    c->nctx--;
    tc_release(c->ctx[c->nctx].dict);
}

/* Keys beginning with '$' are escaped with one more '$'. */
static tc_value *escaped_key(const char *key) {
    if (key[0] != '$') return tc_string_cstr(key);
    size_t l = strlen(key);
    char *t = malloc(l + 2);
    if (!t) return NULL;
    t[0] = '$';
    memcpy(t + 1, key, l + 1);
    tc_value *v = tc_string_cstr(t);
    free(t);
    return v;
}

static tc_value *generic_key(tc_coder *c) {
    char t[24];
    snprintf(t, sizeof t, "$%u", c->ctx[c->nctx - 1].generic++);
    return tc_string_cstr(t);
}

/* ------------------------------------------------------------------ */
/* archiver                                                           */

tc_coder *tc_archiver_new(const tc_runtime *rt, int requires_secure) {
    tc_coder *c = calloc(1, sizeof *c);
    if (!c) return NULL;
    c->rt = rt;
    c->archiving = 1;
    c->secure = requires_secure;
    tc_value *top = tc_dict(), *null = tc_string_cstr("$null");
    c->objs = malloc(16 * sizeof *c->objs);
    c->capobjs = 16;
    if (!top || !null || !c->objs || push_ctx(c, top)) {
        tc_release(top);
        tc_release(null);
        tc_coder_free(c);
        return NULL;
    }
    tc_release(top);
    c->objs[c->nobjs++] = null; /* UID 0 */
    return c;
}

static size_t hash_ptr(const void *p, size_t cap) {
    uint64_t x = (uint64_t)(uintptr_t)p;
    x ^= x >> 33;
    x *= 0xff51afd7ed558ccdULL;
    x ^= x >> 33;
    return (size_t)x & (cap - 1);
}

static int map_get(tc_coder *c, void *obj, uint32_t *uid) {
    if (!c->map_cap) return 0;
    for (size_t i = hash_ptr(obj, c->map_cap);; i = (i + 1) & (c->map_cap - 1)) {
        if (!c->map_k[i]) return 0;
        if (c->map_k[i] == obj) { *uid = c->map_v[i]; return 1; }
    }
}

static int map_put(tc_coder *c, void *obj, uint32_t uid) {
    if ((c->map_n + 1) * 2 > c->map_cap) {
        size_t nc = c->map_cap ? c->map_cap * 2 : 64;
        void **nk = calloc(nc, sizeof *nk);
        uint32_t *nv = calloc(nc, sizeof *nv);
        if (!nk || !nv) { free(nk); free(nv); return -1; }
        for (size_t i = 0; i < c->map_cap; i++)
            if (c->map_k[i]) {
                size_t j = hash_ptr(c->map_k[i], nc);
                while (nk[j]) j = (j + 1) & (nc - 1);
                nk[j] = c->map_k[i];
                nv[j] = c->map_v[i];
            }
        free(c->map_k);
        free(c->map_v);
        c->map_k = nk;
        c->map_v = nv;
        c->map_cap = nc;
    }
    size_t i = hash_ptr(obj, c->map_cap);
    while (c->map_k[i]) i = (i + 1) & (c->map_cap - 1);
    c->map_k[i] = obj;
    c->map_v[i] = uid;
    c->map_n++;
    return 0;
}

/* Reserve the next $objects slot (filled with the "$null" placeholder). */
static int64_t reserve(tc_coder *c) {
    if (c->nobjs == c->capobjs) {
        tc_value **n = realloc(c->objs, c->capobjs * 2 * sizeof *n);
        if (!n) return -1;
        c->objs = n;
        c->capobjs *= 2;
    }
    c->objs[c->nobjs] = tc_retain(c->objs[0]);
    return (int64_t)c->nobjs++;
}

static void fill(tc_coder *c, uint32_t uid, tc_value *v) {
    tc_release(c->objs[uid]);
    c->objs[uid] = v; /* takes v's reference */
}

static int set_in_ctx(tc_coder *c, const char *key, tc_value *v) {
    tc_value *k = key ? escaped_key(key) : generic_key(c);
    int r = k ? tc_dict_set(c->ctx[c->nctx - 1].dict, k, v) : -1;
    tc_release(k);
    if (r) tc_coder_fail(c, TC_ERR_NOMEM, "out of memory");
    return r ? TC_ERR_NOMEM : 0;
}

/* Class dictionary reference ($classname, $classes), one per class name. */
static int64_t class_ref(tc_coder *c, const tc_class *cls) {
    for (size_t i = 0; i < c->nclasses; i++)
        if (!strcmp(c->classes[i].name, cls->name)) return c->classes[i].uid;
    tc_value *d = tc_dict(), *chain = tc_array(), *nm = tc_string_cstr(cls->name);
    int ok = d && chain && nm && !tc_dict_set_cstr(d, "$classname", nm);
    for (const tc_class *k = cls; ok && k; k = k->super) {
        tc_value *s = tc_string_cstr(k->name);
        ok = s && !tc_array_append(chain, s);
        tc_release(s);
    }
    ok = ok && !tc_dict_set_cstr(d, "$classes", chain);
    tc_release(chain);
    tc_release(nm);
    int64_t uid = ok ? reserve(c) : -1;
    void *nc = uid >= 0 ? realloc(c->classes, (c->nclasses + 1) * sizeof *c->classes) : NULL;
    if (!nc) {
        tc_release(d);
        tc_coder_fail(c, TC_ERR_NOMEM, "out of memory");
        return -1;
    }
    c->classes = nc;
    c->classes[c->nclasses].name = cls->name;
    c->classes[c->nclasses].uid = (uint32_t)uid;
    c->nclasses++;
    fill(c, (uint32_t)uid, d);
    return uid;
}

/* Encodes obj (if not yet encoded); returns its UID, or -1 (error) / -2
 * (conditional object not encoded unconditionally, nothing to store). */
static int64_t encode_ref(tc_coder *c, void *obj, int conditional) {
    if (c->err.code) return -1;
    if (c->finished) {
        tc_coder_fail(c, TC_ERR_CODER_INVALID_VALUE, "encoding after finishEncoding");
        return -1;
    }
    if (!obj) return 0;
    uint32_t uid;
    if (map_get(c, obj, &uid)) return uid;
    if (conditional) return -2;
    const tc_class *cls = c->rt->class_of(c->rt->ctx, obj);
    if (!cls) {
        tc_coder_fail(c, TC_ERR_CODER_INVALID_VALUE, "object does not conform to NSCoding");
        return -1;
    }
    if (c->secure && !cls->supports_secure_coding) {
        tc_coder_fail(c, TC_ERR_CODER_INVALID_VALUE,
                      "This coder requires that archived classes adopt NSSecureCoding. Class '%s' does not adopt it.",
                      cls->name);
        return -1;
    }
    int64_t r = reserve(c);
    if (r < 0 || map_put(c, obj, (uint32_t)r)) {
        tc_coder_fail(c, TC_ERR_NOMEM, "out of memory");
        return -1;
    }
    uid = (uint32_t)r;
    if (cls->to_plist) {
        tc_value *v = cls->to_plist(c->rt->ctx, obj);
        if (!v) {
            tc_coder_fail(c, TC_ERR_CODER_INVALID_VALUE, "class '%s' produced no value", cls->name);
            return -1;
        }
        fill(c, uid, v);
        return uid;
    }
    if (!cls->encode) {
        tc_coder_fail(c, TC_ERR_CODER_INVALID_VALUE, "class '%s' does not implement encodeWithCoder:", cls->name);
        return -1;
    }
    if (c->nctx > TC_MAX_DEPTH) {
        tc_coder_fail(c, TC_ERR_CODER_INVALID_VALUE, "object graph nested too deeply");
        return -1;
    }
    tc_value *d = tc_dict();
    if (!d || push_ctx(c, d)) {
        tc_release(d);
        tc_coder_fail(c, TC_ERR_NOMEM, "out of memory");
        return -1;
    }
    int er = cls->encode(c->rt->ctx, obj, c);
    const tc_class *acls = cls;
    if (cls->archive_name) { /* classForKeyedArchiver */
        const tc_class *m = c->rt->class_named(c->rt->ctx, cls->archive_name);
        if (m) acls = m;
    }
    int64_t cref = (!er && !c->err.code) ? class_ref(c, acls) : -1;
    if (cref >= 0) {
        tc_value *u = tc_uid((uint64_t)cref), *k = tc_string_cstr("$class");
        if (!u || !k || tc_dict_set(d, k, u)) tc_coder_fail(c, TC_ERR_NOMEM, "out of memory");
        tc_release(u);
        tc_release(k);
    }
    pop_ctx(c);
    if (er && !c->err.code) tc_coder_fail(c, er, "encodeWithCoder: failed for class '%s'", cls->name);
    if (c->err.code) { tc_release(d); return -1; }
    fill(c, uid, d);
    return uid;
}

static int encode_obj_key(tc_coder *c, const char *key, void *obj, int conditional) {
    int64_t uid = encode_ref(c, obj, conditional);
    if (uid == -2) return 0;
    if (uid < 0) return c->err.code;
    tc_value *u = tc_uid((uint64_t)uid);
    int r = u ? set_in_ctx(c, key, u) : TC_ERR_NOMEM;
    tc_release(u);
    return r;
}

static int archiver_ok(tc_coder *c) {
    if (!c->archiving) {
        tc_coder_fail(c, TC_ERR_CODER_INVALID_VALUE, "encode called on an unarchiver");
        return 0;
    }
    if (c->finished) {
        tc_coder_fail(c, TC_ERR_CODER_INVALID_VALUE, "encoding after finishEncoding");
        return 0;
    }
    return !c->err.code;
}

int tc_encode_object(tc_coder *c, const char *key, void *obj) {
    return archiver_ok(c) ? encode_obj_key(c, key, obj, 0) : c->err.code;
}
int tc_encode_conditional_object(tc_coder *c, const char *key, void *obj) {
    return archiver_ok(c) ? encode_obj_key(c, key, obj, 1) : c->err.code;
}
int tc_encode_object_unkeyed(tc_coder *c, void *obj) {
    return archiver_ok(c) ? encode_obj_key(c, NULL, obj, 0) : c->err.code;
}

static int encode_value(tc_coder *c, const char *key, tc_value *v) {
    int r = !archiver_ok(c) ? c->err.code : v ? set_in_ctx(c, key, v) : TC_ERR_NOMEM;
    if (!v) tc_coder_fail(c, TC_ERR_NOMEM, "out of memory");
    tc_release(v);
    return r;
}
int tc_encode_bool(tc_coder *c, const char *key, int b) { return encode_value(c, key, tc_bool(b)); }
int tc_encode_int(tc_coder *c, const char *key, int64_t v) { return encode_value(c, key, tc_int(v)); }
int tc_encode_float(tc_coder *c, const char *key, float v) { return encode_value(c, key, tc_real32(v)); }
int tc_encode_double(tc_coder *c, const char *key, double v) { return encode_value(c, key, tc_real(v)); }
int tc_encode_bytes(tc_coder *c, const char *key, const void *p, size_t n) {
    return encode_value(c, key, tc_data(p, n));
}

int tc_encode_object_array(tc_coder *c, const char *key, void *const *objs, size_t n) {
    if (!archiver_ok(c)) return c->err.code;
    tc_value *a = tc_array();
    for (size_t i = 0; a && i < n; i++) {
        int64_t uid = encode_ref(c, objs[i], 0);
        if (uid < 0) { tc_release(a); return c->err.code; }
        tc_value *u = tc_uid((uint64_t)uid);
        int r = !u || tc_array_append(a, u);
        tc_release(u);
        if (r) { tc_release(a); a = NULL; }
    }
    if (!a) {
        tc_coder_fail(c, TC_ERR_NOMEM, "out of memory");
        return TC_ERR_NOMEM;
    }
    return encode_value(c, key, a);
}

int tc_encode_value_of_objc_type(tc_coder *c, const char *type, const void *addr) {
    (void)type;
    (void)addr;
    tc_error e = {0, ""};
    tc_unsupported("nscoder_objc_type", &e);
    tc_coder_fail(c, e.code, "%s", e.message);
    return e.code;
}

int tc_archiver_finish(tc_coder *c, tc_plist_format fmt, tc_buf *out, tc_error *err) {
    if (err) err->code = 0;
    if (!c->archiving) {
        tc_seterr(err, TC_ERR_CODER_INVALID_VALUE, "not an archiver");
        return TC_ERR_CODER_INVALID_VALUE;
    }
    if (!c->err.code && !c->finished) {
        tc_value *root = tc_dict(), *objects = tc_array();
        tc_value *ver = tc_int(ARCHIVE_VERSION), *arch = tc_string_cstr("NSKeyedArchiver");
        int ok = root && objects && ver && arch;
        for (size_t i = 0; ok && i < c->nobjs; i++) ok = !tc_array_append(objects, c->objs[i]);
        ok = ok && !tc_dict_set_cstr(root, "$version", ver) && !tc_dict_set_cstr(root, "$archiver", arch) &&
             !tc_dict_set_cstr(root, "$top", c->ctx[0].dict) && !tc_dict_set_cstr(root, "$objects", objects);
        tc_release(objects);
        tc_release(ver);
        tc_release(arch);
        if (!ok) {
            tc_release(root);
            tc_coder_fail(c, TC_ERR_NOMEM, "out of memory");
        } else {
            c->result = root;
            c->finished = 1;
        }
    }
    if (c->err.code) {
        if (err) *err = c->err;
        return c->err.code;
    }
    if (!out) return 0;
    return tc_plist_write(c->result, fmt, out, err);
}

tc_value *tc_archiver_plist(tc_coder *c) { return c->result ? tc_retain(c->result) : NULL; }

int tc_archive_root(const tc_runtime *rt, void *root, int requires_secure, tc_plist_format fmt,
                    tc_buf *out, tc_error *err) {
    tc_coder *c = tc_archiver_new(rt, requires_secure);
    if (!c) {
        tc_seterr(err, TC_ERR_NOMEM, "out of memory");
        return TC_ERR_NOMEM;
    }
    tc_encode_object(c, "root", root);
    int r = tc_archiver_finish(c, fmt, out, err);
    tc_coder_free(c);
    return r;
}

/* ------------------------------------------------------------------ */
/* unarchiver                                                         */

static void *ufail(tc_coder *c, const char *fmt, ...) {
    if (!c->err.code) {
        c->err.code = TC_ERR_CODER_READ_CORRUPT;
        va_list ap;
        va_start(ap, fmt);
        vsnprintf(c->err.message, sizeof c->err.message, fmt, ap);
        va_end(ap);
    }
    return NULL;
}

tc_coder *tc_unarchiver_new(const tc_runtime *rt, const uint8_t *p, size_t n, int requires_secure,
                            tc_error *err) {
    if (err) err->code = 0;
    tc_error perr = {0, ""};
    tc_value *pl = tc_plist_read(p, n, NULL, &perr);
    const char *why = NULL;
    tc_value *arch = NULL, *ver = NULL, *top = NULL, *objs = NULL;
    if (!pl) why = "Unable to read archive. The data may be corrupt.";
    else if (pl->type != TC_DICT) why = "Unable to read archive. The data may be corrupt.";
    else if (!(arch = tc_dict_get_cstr(pl, "$archiver")) || !tc_string_eq_cstr(arch, "NSKeyedArchiver"))
        why = "Unknown archiver. The data may be corrupt.";
    else if (!(ver = tc_dict_get_cstr(pl, "$version")) || ver->type != TC_INT || tc_int_is128(ver) ||
             tc_int_value(ver) != ARCHIVE_VERSION)
        why = "Unknown archive version. The data may be corrupt.";
    else if (!(top = tc_dict_get_cstr(pl, "$top")) || top->type != TC_DICT ||
             !(objs = tc_dict_get_cstr(pl, "$objects")) || objs->type != TC_ARRAY)
        why = "Unable to read archive contents. The data may be corrupt.";
    if (why) {
        tc_release(pl);
        tc_seterr(err, TC_ERR_PLIST_READ_CORRUPT, "%s", why);
        return NULL;
    }
    tc_coder *c = calloc(1, sizeof *c);
    size_t no = tc_count(objs);
    if (c) {
        c->slots = calloc(no ? no : 1, sizeof *c->slots);
        c->class_cache = calloc(no ? no : 1, sizeof *c->class_cache);
    }
    if (!c || !c->slots || !c->class_cache || push_ctx(c, top)) {
        tc_release(pl);
        tc_coder_free(c);
        tc_seterr(err, TC_ERR_NOMEM, "out of memory");
        return NULL;
    }
    c->rt = rt;
    c->secure = requires_secure;
    c->plist = pl;
    c->objects = objs;
    return c;
}

static int push_allow(tc_coder *c, const tc_class *const *cls, size_t n) {
    if (c->nallow == c->capallow) {
        size_t nc = c->capallow ? c->capallow * 2 : 8;
        allow_t *a = realloc(c->allow, nc * sizeof *a);
        if (!a) return -1;
        c->allow = a;
        c->capallow = nc;
    }
    c->allow[c->nallow].cls = cls;
    c->allow[c->nallow].n = n;
    c->nallow++;
    return 0;
}

static int class_allowed(tc_coder *c, const tc_class *cls) {
    if (!c->secure) return 1;
    if (!c->nallow) return 0;
    const allow_t *a = &c->allow[c->nallow - 1];
    for (size_t i = 0; i < a->n; i++)
        if (tc_class_is_subclass(cls, a->cls[i])) return 1;
    return 0;
}

static void *refuse(tc_coder *c, const tc_class *cls, const char *key) {
    char list[160] = "";
    size_t o = 0;
    if (c->nallow) {
        const allow_t *a = &c->allow[c->nallow - 1];
        for (size_t i = 0; i < a->n && o + 2 < sizeof list; i++)
            o += (size_t)snprintf(list + o, sizeof list - o, "%s'%s'", i ? ", " : "", a->cls[i]->name);
    }
    return ufail(c, "value for key '%s' was of unexpected class '%s'. Allowed classes are '{(%s)}'.",
                 key ? key : "(unkeyed)", cls->name, list);
}

/* Resolve and vet the class dictionary at uid `cref`. */
static const tc_class *resolve_class(tc_coder *c, tc_value *cref, const char *key) {
    if (!cref || cref->type != TC_UID || cref->u.uid >= tc_count(c->objects))
        return ufail(c, "Invalid class reference. The data may be corrupt.");
    uint64_t cu = cref->u.uid;
    const tc_class *cls = c->class_cache[cu];
    if (!cls) {
        tc_value *cd = tc_array_get(c->objects, cu);
        tc_value *nm = cd && cd->type == TC_DICT ? tc_dict_get_cstr(cd, "$classname") : NULL;
        if (!nm || nm->type != TC_STRING) return ufail(c, "Invalid class. The data may be corrupt.");
        char *name = tc_string_dup_utf8(nm);
        if (!name) return ufail(c, "out of memory");
        cls = c->rt->class_named(c->rt->ctx, name);
        tc_value *hints = cls ? NULL : tc_dict_get_cstr(cd, "$classhints");
        for (size_t i = 0; hints && hints->type == TC_ARRAY && !cls && i < tc_count(hints); i++) {
            tc_value *h = tc_array_get(hints, i);
            char *hn = h->type == TC_STRING ? tc_string_dup_utf8(h) : NULL;
            if (hn) cls = c->rt->class_named(c->rt->ctx, hn);
            free(hn);
        }
        if (!cls) {
            ufail(c, "cannot decode object of class (%s) for key (%s); the class may be defined in source "
                     "code or a library that is not linked", name, key ? key : "(unkeyed)");
            free(name);
            return NULL;
        }
        free(name);
        c->class_cache[cu] = cls;
    }
    return cls;
}

static void *decode_ref(tc_coder *c, tc_value *ref, const char *key) {
    if (c->err.code) return NULL;
    if (!ref) return NULL;
    if (ref->type != TC_UID) return ufail(c, "Object for key '%s' is not a reference. The data may be corrupt.", key ? key : "(unkeyed)");
    uint64_t uid = ref->u.uid;
    if (uid >= tc_count(c->objects)) return ufail(c, "Invalid object reference %llu. The data may be corrupt.", (unsigned long long)uid);
    if (uid == 0) return NULL;
    tc_value *v = tc_array_get(c->objects, uid);
    if (v->type == TC_STRING && tc_string_eq_cstr(v, "$null")) return NULL;
    const tc_class *cls;
    if (v->type != TC_DICT) {
        cls = c->rt->class_for_plist(c->rt->ctx, v);
        if (!cls || !cls->from_plist) return ufail(c, "Invalid object encoding %llu. The data may be corrupt.", (unsigned long long)uid);
    } else if (!(cls = resolve_class(c, tc_dict_get_cstr(v, "$class"), key))) {
        return NULL;
    }
    /* Vet the class before the cache: a later reference may allow fewer classes. */
    if (c->secure && !cls->supports_secure_coding)
        return ufail(c, "This decoder will only decode classes that adopt NSSecureCoding. Class '%s' does not adopt it.", cls->name);
    if (!class_allowed(c, cls)) return refuse(c, cls, key);

    slot_t *s = &c->slots[uid];
    if (s->state) return c->rt->retain(c->rt->ctx, s->obj);
    if (v->type != TC_DICT) {
        void *o = cls->from_plist(c->rt->ctx, v);
        if (!o) return ufail(c, "Class %s failed to decode. The data may be corrupt.", cls->name);
        s->obj = o;
        s->state = 2;
        return c->rt->retain(c->rt->ctx, o);
    }
    if (!cls->alloc || !cls->init_with_coder)
        return ufail(c, "Class %s is not decodable. The data may be corrupt.", cls->name);
    if (c->depth >= TC_MAX_DEPTH) return ufail(c, "Archive nested too deeply. The data may be corrupt.");
    void *self = cls->alloc(c->rt->ctx, cls);
    if (!self || push_ctx(c, v)) {
        if (self) c->rt->release(c->rt->ctx, self);
        tc_coder_fail(c, TC_ERR_NOMEM, "out of memory");
        return NULL;
    }
    s->obj = self; /* visible to cycles while initWithCoder: runs */
    s->state = 1;
    c->depth++;
    void *o = cls->init_with_coder(c->rt->ctx, self, c);
    c->depth--;
    pop_ctx(c);
    if (!o || c->err.code) {
        if (o) c->rt->release(c->rt->ctx, o);
        s->obj = NULL;
        s->state = 0;
        return ufail(c, "Class %s failed to decode. The data may be corrupt.", cls->name);
    }
    s->obj = o; /* cache owns the +1 from init */
    s->state = 2;
    return c->rt->retain(c->rt->ctx, o);
}

static int unarchiver_ok(tc_coder *c) {
    if (c->archiving) {
        tc_coder_fail(c, TC_ERR_CODER_INVALID_VALUE, "decode called on an archiver");
        return 0;
    }
    return !c->err.code;
}

static tc_value *lookup(tc_coder *c, const char *key) {
    tc_value *k = escaped_key(key);
    if (!k) return NULL;
    tc_value *v = tc_dict_get(c->ctx[c->nctx - 1].dict, k);
    tc_release(k);
    return v;
}

int tc_contains_value(tc_coder *c, const char *key) {
    return unarchiver_ok(c) && lookup(c, key) != NULL;
}

static void *decode_with(tc_coder *c, tc_value *ref, const char *key, const tc_class *const *allowed, size_t n,
                         int push) {
    if (push && push_allow(c, allowed, n)) {
        tc_coder_fail(c, TC_ERR_NOMEM, "out of memory");
        return NULL;
    }
    void *o = decode_ref(c, ref, key);
    if (push) c->nallow--;
    return o;
}

void *tc_decode_object(tc_coder *c, const char *key) {
    if (!unarchiver_ok(c)) return NULL;
    return decode_with(c, lookup(c, key), key, NULL, 0, 0);
}

void *tc_decode_object_of_classes(tc_coder *c, const char *key, const tc_class *const *allowed, size_t n) {
    if (!unarchiver_ok(c)) return NULL;
    return decode_with(c, lookup(c, key), key, allowed, n, 1);
}

void *tc_unarchiver_decode_top(tc_coder *c, const char *key, const tc_class *const *allowed, size_t n) {
    if (!unarchiver_ok(c)) return NULL;
    if (c->nctx != 1) {
        tc_coder_fail(c, TC_ERR_CODER_READ_CORRUPT, "Can only call decodeTopLevelObject(forKey:) when decoding top level objects.");
        return NULL;
    }
    return decode_with(c, lookup(c, key), key, allowed, n, allowed != NULL);
}

void *tc_decode_object_unkeyed(tc_coder *c) {
    if (!unarchiver_ok(c)) return NULL;
    char t[24];
    snprintf(t, sizeof t, "$%u", c->ctx[c->nctx - 1].generic++);
    tc_value *k = tc_string_cstr(t);
    tc_value *ref = k ? tc_dict_get(c->ctx[c->nctx - 1].dict, k) : NULL;
    tc_release(k);
    return decode_with(c, ref, NULL, NULL, 0, 0);
}

/* Scalars: missing key -> 0; a value of the wrong kind fails the coder. */
static tc_value *scalar(tc_coder *c, const char *key, int want_number) {
    if (!unarchiver_ok(c)) return NULL;
    tc_value *v = lookup(c, key);
    if (!v) return NULL;
    int ok = want_number ? (v->type == TC_INT || v->type == TC_REAL || v->type == TC_BOOL) : v->type == TC_DATA;
    if (!ok) return ufail(c, "value for key '%s' was of unexpected type. The data may be corrupt.", key);
    return v;
}

int tc_decode_bool(tc_coder *c, const char *key) {
    tc_value *v = scalar(c, key, 1);
    if (!v) return 0;
    return v->type == TC_BOOL ? v->u.b : tc_real_value(v) != 0;
}

int64_t tc_decode_int(tc_coder *c, const char *key) {
    tc_value *v = scalar(c, key, 1);
    if (!v) return 0;
    if (v->type == TC_BOOL) return v->u.b;
    if (v->type == TC_REAL) return (int64_t)v->u.r.d;
    return tc_int_value(v);
}

double tc_decode_double(tc_coder *c, const char *key) {
    tc_value *v = scalar(c, key, 1);
    if (!v) return 0;
    if (v->type == TC_BOOL) return v->u.b;
    return tc_real_value(v);
}

float tc_decode_float(tc_coder *c, const char *key) { return (float)tc_decode_double(c, key); }

const uint8_t *tc_decode_bytes(tc_coder *c, const char *key, size_t *n) {
    *n = 0;
    tc_value *v = scalar(c, key, 0);
    return v ? tc_data_bytes(v, n) : NULL;
}

size_t tc_decode_object_array(tc_coder *c, const char *key, const tc_class *const *allowed, size_t n_allowed,
                              void ***out) {
    *out = NULL;
    if (!unarchiver_ok(c)) return 0;
    tc_value *a = lookup(c, key);
    if (!a) return 0;
    if (a->type != TC_ARRAY) {
        ufail(c, "value for key '%s' is not an array of references. The data may be corrupt.", key);
        return 0;
    }
    size_t n = tc_count(a);
    void **objs = calloc(n ? n : 1, sizeof *objs);
    if (!objs) {
        tc_coder_fail(c, TC_ERR_NOMEM, "out of memory");
        return 0;
    }
    for (size_t i = 0; i < n; i++) {
        tc_value *ref = tc_array_get(a, i);
        objs[i] = decode_with(c, ref, key, allowed, n_allowed, allowed != NULL);
        if (c->err.code) {
            for (size_t k = 0; k < i; k++)
                if (objs[k]) c->rt->release(c->rt->ctx, objs[k]);
            free(objs);
            return 0;
        }
    }
    *out = objs;
    return n;
}

void *tc_unarchive_root(const tc_runtime *rt, const uint8_t *p, size_t n, int requires_secure,
                        const tc_class *const *allowed, size_t n_allowed, tc_error *err) {
    tc_coder *c = tc_unarchiver_new(rt, p, n, requires_secure, err);
    if (!c) return NULL;
    void *o = tc_unarchiver_decode_top(c, "root", allowed, n_allowed);
    if (c->err.code) {
        if (o) rt->release(rt->ctx, o);
        o = NULL;
        if (err) *err = c->err;
    }
    tc_coder_free(c);
    return o;
}

void tc_coder_free(tc_coder *c) {
    if (!c) return;
    while (c->nctx) pop_ctx(c);
    free(c->ctx);
    for (size_t i = 0; i < c->nobjs; i++) tc_release(c->objs[i]);
    free(c->objs);
    free(c->map_k);
    free(c->map_v);
    free(c->classes);
    tc_release(c->result);
    if (c->slots) {
        size_t no = c->objects ? tc_count(c->objects) : 0;
        for (size_t i = 0; i < no; i++)
            if (c->slots[i].state == 2) c->rt->release(c->rt->ctx, c->slots[i].obj);
    }
    free(c->slots);
    free(c->class_cache);
    free(c->allow);
    tc_release(c->plist);
    free(c);
}
