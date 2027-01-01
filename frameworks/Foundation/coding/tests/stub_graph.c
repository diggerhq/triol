/* STUB object graph (see stub_graph.h). Class shapes mirror how Foundation
 * archives these classes on macOS: NSString/NSNumber/NSData as plain plist
 * values; NSArray "NS.objects"; NSDictionary "NS.keys"/"NS.objects"; NSDate
 * "NS.time"; NSMutableString "NS.string"; NSNull with no keys. */
#include "stub_graph.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static sobj **arena;
static size_t arena_n, arena_cap;

static sobj *new_obj(const tc_class *cls) {
    if (arena_n == arena_cap) {
        arena_cap = arena_cap ? arena_cap * 2 : 64;
        arena = realloc(arena, arena_cap * sizeof *arena);
        if (!arena) abort();
    }
    sobj *o = calloc(1, sizeof *o);
    if (!o) abort();
    o->cls = cls;
    o->refs = 1;
    arena[arena_n++] = o;
    return o;
}

void stub_reset(void) {
    for (size_t i = 0; i < arena_n; i++) {
        tc_release(arena[i]->pv);
        free(arena[i]->items);
        free(arena[i]->keys);
        free(arena[i]);
    }
    free(arena);
    arena = NULL;
    arena_n = arena_cap = 0;
}

long stub_live_refs(void) {
    long t = 0;
    for (size_t i = 0; i < arena_n; i++) t += arena[i]->refs;
    return t;
}

/* ---- runtime ---- */
static const tc_class *all_classes[] = {&SObject, &SString, &SMutableString, &SNumber, &SData, &SArray,
                                        &SMutableArray, &SDictionary, &SDate, &SNull, &SPerson, &SGadget,
                                        &SLegacy};

static const tc_class *rt_class_of(void *ctx, void *obj) {
    (void)ctx;
    return ((sobj *)obj)->cls;
}
static const tc_class *rt_class_named(void *ctx, const char *name) {
    (void)ctx;
    for (size_t i = 0; i < sizeof all_classes / sizeof *all_classes; i++)
        if (!strcmp(all_classes[i]->name, name)) return all_classes[i];
    return NULL;
}
static const tc_class *rt_class_for_plist(void *ctx, const tc_value *v) {
    (void)ctx;
    switch (tc_type_of(v)) {
    case TC_STRING: return &SString;
    case TC_INT: case TC_REAL: case TC_BOOL: return &SNumber;
    case TC_DATA: return &SData;
    default: return NULL;
    }
}
static void *rt_retain(void *ctx, void *o) {
    (void)ctx;
    if (o) ((sobj *)o)->refs++;
    return o;
}
static void rt_release(void *ctx, void *o) {
    (void)ctx;
    if (o && --((sobj *)o)->refs < 0) {
        fprintf(stderr, "stub: over-release\n");
        abort();
    }
}

const tc_runtime stub_runtime = {NULL, rt_class_of, rt_class_named, rt_class_for_plist, rt_retain, rt_release};

/* ---- direct classes ---- */
static tc_value *direct_to_plist(void *ctx, void *obj) {
    (void)ctx;
    return tc_retain(((sobj *)obj)->pv);
}
static void *str_from_plist(void *ctx, const tc_value *v) {
    (void)ctx;
    sobj *o = new_obj(&SString);
    o->pv = tc_retain((tc_value *)v);
    return o;
}
static void *num_from_plist(void *ctx, const tc_value *v) {
    (void)ctx;
    sobj *o = new_obj(&SNumber);
    o->pv = tc_retain((tc_value *)v);
    return o;
}
static void *data_from_plist(void *ctx, const tc_value *v) {
    (void)ctx;
    sobj *o = new_obj(&SData);
    o->pv = tc_retain((tc_value *)v);
    return o;
}

static void *gen_alloc(void *ctx, const tc_class *cls) {
    (void)ctx;
    return new_obj(cls);
}

/* ---- NSArray / NSMutableArray ---- */
static int array_encode(void *ctx, void *obj, tc_coder *c) {
    (void)ctx;
    sobj *o = obj;
    return tc_encode_object_array(c, "NS.objects", (void *const *)o->items, o->n);
}
static void *array_init(void *ctx, void *self, tc_coder *c) {
    (void)ctx;
    sobj *o = self;
    void **items;
    /* decodeObjectForKey: semantics: inherit the caller's allowed classes */
    o->n = tc_decode_object_array(c, "NS.objects", NULL, 0, &items);
    if (tc_coder_error(c)) return NULL;
    o->items = (sobj **)items;
    o->initialised = 1;
    return o;
}

/* ---- NSDictionary ---- */
static int dict_encode(void *ctx, void *obj, tc_coder *c) {
    (void)ctx;
    sobj *o = obj;
    int r = tc_encode_object_array(c, "NS.keys", (void *const *)o->keys, o->n);
    return r ? r : tc_encode_object_array(c, "NS.objects", (void *const *)o->items, o->n);
}
static void *dict_init(void *ctx, void *self, tc_coder *c) {
    (void)ctx;
    sobj *o = self;
    void **k, **v;
    size_t nk = tc_decode_object_array(c, "NS.keys", NULL, 0, &k);
    size_t nv = tc_decode_object_array(c, "NS.objects", NULL, 0, &v);
    if (tc_coder_error(c)) return NULL;
    if (nk != nv) {
        tc_coder_fail(c, TC_ERR_CODER_READ_CORRUPT, "NSDictionary key/object count mismatch");
        free(k);
        free(v);
        return NULL;
    }
    o->keys = (sobj **)k;
    o->items = (sobj **)v;
    o->n = nk;
    o->initialised = 1;
    return o;
}

/* ---- NSDate, NSMutableString, NSNull ---- */
static int date_encode(void *ctx, void *obj, tc_coder *c) {
    (void)ctx;
    return tc_encode_double(c, "NS.time", ((sobj *)obj)->time);
}
static void *date_init(void *ctx, void *self, tc_coder *c) {
    (void)ctx;
    sobj *o = self;
    o->time = tc_decode_double(c, "NS.time");
    o->initialised = 1;
    return tc_coder_error(c) ? NULL : o;
}
static int mstr_encode(void *ctx, void *obj, tc_coder *c) {
    (void)ctx;
    /* -encodeWithCoder: encodes an immutable NSString copy under NS.string */
    return tc_encode_object(c, "NS.string", ((sobj *)obj)->name);
}
static void *mstr_init(void *ctx, void *self, tc_coder *c) {
    (void)ctx;
    sobj *o = self;
    const tc_class *const only[] = {&SString};
    sobj *s = tc_decode_object_of_classes(c, "NS.string", only, 1);
    if (!s) return NULL;
    o->pv = tc_retain(s->pv);
    o->name = s; /* keeps the decoded +1 */
    o->initialised = 1;
    return o;
}
static int null_encode(void *ctx, void *obj, tc_coder *c) {
    (void)ctx;
    (void)obj;
    (void)c;
    return 0;
}
static void *null_init(void *ctx, void *self, tc_coder *c) {
    (void)ctx;
    (void)c;
    ((sobj *)self)->initialised = 1;
    return self;
}

/* ---- Person: secure, with a back-reference cycle and nested collection ---- */
static int person_encode(void *ctx, void *obj, tc_coder *c) {
    (void)ctx;
    sobj *o = obj;
    int r = 0;
    r = r ? r : tc_encode_object(c, "name", o->name);
    r = r ? r : tc_encode_int(c, "age", o->age);
    r = r ? r : tc_encode_double(c, "score", o->score);
    r = r ? r : tc_encode_float(c, "ratio", o->ratio);
    r = r ? r : tc_encode_bool(c, "flag", o->flag);
    r = r ? r : tc_encode_bytes(c, "blob", o->blob, o->blob_n);
    r = r ? r : tc_encode_object(c, "friend", o->friend_);
    r = r ? r : tc_encode_object(c, "tags", o->tags);
    r = r ? r : tc_encode_object(c, "$weird", o->gadget); /* exercises "$" key escaping */
    return r;
}
static void *person_init(void *ctx, void *self, tc_coder *c) {
    (void)ctx;
    sobj *o = self;
    const tc_class *const name_cls[] = {&SString};
    const tc_class *const friend_cls[] = {&SPerson};
    const tc_class *const tag_cls[] = {&SArray, &SString, &SNumber, &SDate, &SDictionary, &SNull, &SData};
    o->name = tc_decode_object_of_classes(c, "name", name_cls, 1);
    o->age = tc_decode_int(c, "age");
    o->score = tc_decode_double(c, "score");
    o->ratio = tc_decode_float(c, "ratio");
    o->flag = tc_decode_bool(c, "flag");
    size_t n;
    const uint8_t *b = tc_decode_bytes(c, "blob", &n);
    if (b && n <= sizeof o->blob) {
        memcpy(o->blob, b, n);
        o->blob_n = n;
    }
    o->friend_ = tc_decode_object_of_classes(c, "friend", friend_cls, 1);
    o->tags = tc_decode_object_of_classes(c, "tags", tag_cls, 7);
    /* Gadget is deliberately NOT allowed here: an archive carrying one must
     * be refused under secure coding (negative control). */
    o->gadget = tc_decode_object_of_classes(c, "$weird", friend_cls, 1);
    if (tc_coder_error(c)) return NULL;
    o->initialised = 1;
    return o;
}

static int gadget_encode(void *ctx, void *obj, tc_coder *c) {
    (void)ctx;
    (void)obj;
    return tc_encode_int(c, "power", 9000);
}
static void *gadget_init(void *ctx, void *self, tc_coder *c) {
    (void)ctx;
    ((sobj *)self)->age = tc_decode_int(c, "power");
    ((sobj *)self)->initialised = 1;
    return self;
}

const tc_class SObject = {"NSObject", NULL, 1, NULL, NULL, NULL, NULL, NULL, NULL};
const tc_class SString = {"NSString", &SObject, 1, NULL, direct_to_plist, str_from_plist, NULL, NULL, NULL};
const tc_class SMutableString = {"NSMutableString", &SString, 1, NULL, NULL, NULL, mstr_encode, gen_alloc, mstr_init};
const tc_class SNumber = {"NSNumber", &SObject, 1, NULL, direct_to_plist, num_from_plist, NULL, NULL, NULL};
const tc_class SData = {"NSData", &SObject, 1, NULL, direct_to_plist, data_from_plist, NULL, NULL, NULL};
const tc_class SArray = {"NSArray", &SObject, 1, NULL, NULL, NULL, array_encode, gen_alloc, array_init};
const tc_class SMutableArray = {"NSMutableArray", &SArray, 1, NULL, NULL, NULL, array_encode, gen_alloc, array_init};
const tc_class SDictionary = {"NSDictionary", &SObject, 1, NULL, NULL, NULL, dict_encode, gen_alloc, dict_init};
const tc_class SDate = {"NSDate", &SObject, 1, NULL, NULL, NULL, date_encode, gen_alloc, date_init};
const tc_class SNull = {"NSNull", &SObject, 1, NULL, NULL, NULL, null_encode, gen_alloc, null_init};
const tc_class SPerson = {"Person", &SObject, 1, NULL, NULL, NULL, person_encode, gen_alloc, person_init};
const tc_class SGadget = {"Gadget", &SObject, 1, NULL, NULL, NULL, gadget_encode, gen_alloc, gadget_init};
const tc_class SLegacy = {"Legacy", &SObject, 0, NULL, NULL, NULL, gadget_encode, gen_alloc, gadget_init};

/* ---- constructors ---- */
sobj *s_str(const char *u) {
    sobj *o = new_obj(&SString);
    o->pv = tc_string_cstr(u);
    return o;
}
sobj *s_mstr(const char *u) {
    sobj *o = new_obj(&SMutableString);
    o->pv = tc_string_cstr(u);
    o->name = s_str(u);
    return o;
}
sobj *s_num_int(int64_t v) {
    sobj *o = new_obj(&SNumber);
    o->pv = tc_int(v);
    return o;
}
sobj *s_num_real(double v) {
    sobj *o = new_obj(&SNumber);
    o->pv = tc_real(v);
    return o;
}
sobj *s_num_bool(int b) {
    sobj *o = new_obj(&SNumber);
    o->pv = tc_bool(b);
    return o;
}
sobj *s_data(const void *p, size_t n) {
    sobj *o = new_obj(&SData);
    o->pv = tc_data(p, n);
    return o;
}
sobj *s_date(double t) {
    sobj *o = new_obj(&SDate);
    o->time = t;
    return o;
}
sobj *s_null(void) { return new_obj(&SNull); }
sobj *s_array(const tc_class *cls, size_t n, sobj **items) {
    sobj *o = new_obj(cls);
    o->items = calloc(n ? n : 1, sizeof *o->items);
    memcpy(o->items, items, n * sizeof *items);
    o->n = n;
    return o;
}
sobj *s_dict(size_t n, sobj **keys, sobj **vals) {
    sobj *o = new_obj(&SDictionary);
    o->keys = calloc(n ? n : 1, sizeof *o->keys);
    o->items = calloc(n ? n : 1, sizeof *o->items);
    memcpy(o->keys, keys, n * sizeof *keys);
    memcpy(o->items, vals, n * sizeof *vals);
    o->n = n;
    return o;
}
sobj *s_person(const char *name, int64_t age) {
    sobj *o = new_obj(&SPerson);
    o->name = s_str(name);
    o->age = age;
    return o;
}
sobj *s_gadget(void) { return new_obj(&SGadget); }
sobj *s_legacy(void) { return new_obj(&SLegacy); }

/* ---- describe ---- */
typedef struct {
    char *p;
    size_t n, cap;
    sobj *stack[64];
    int depth;
} dbuf;

static void dput(dbuf *d, const char *s) {
    size_t l = strlen(s);
    if (d->n + l + 1 > d->cap) {
        d->cap = (d->n + l + 1) * 2;
        d->p = realloc(d->p, d->cap);
        if (!d->p) abort();
    }
    memcpy(d->p + d->n, s, l + 1);
    d->n += l;
}

static void describe_value(dbuf *d, const tc_value *v) {
    char t[64];
    switch (tc_type_of(v)) {
    case TC_STRING: {
        char *s = tc_string_dup_utf8(v);
        dput(d, "\"");
        dput(d, s);
        dput(d, "\"");
        free(s);
        break;
    }
    case TC_BOOL: dput(d, tc_bool_value(v) ? "YES" : "NO"); break;
    case TC_INT: snprintf(t, sizeof t, "%lld", (long long)tc_int_value(v)); dput(d, t); break;
    case TC_REAL: snprintf(t, sizeof t, "%.17g", tc_real_value(v)); dput(d, t); break;
    case TC_DATA: {
        size_t n;
        const uint8_t *b = tc_data_bytes(v, &n);
        dput(d, "<");
        for (size_t i = 0; i < n; i++) {
            snprintf(t, sizeof t, "%02x", b[i]);
            dput(d, t);
        }
        dput(d, ">");
        break;
    }
    default: dput(d, "?");
    }
}

static void describe(dbuf *d, sobj *o) {
    char t[96];
    if (!o) { dput(d, "nil"); return; }
    for (int i = 0; i < d->depth; i++)
        if (d->stack[i] == o) { dput(d, "^"); return; }
    if (d->depth == 64) { dput(d, "..."); return; }
    d->stack[d->depth++] = o;
    const tc_class *c = o->cls;
    if (c->to_plist || c == &SMutableString) {
        if (c == &SMutableString) dput(d, "M");
        describe_value(d, o->pv);
    } else if (c == &SDate) {
        snprintf(t, sizeof t, "Date(%.17g)", o->time);
        dput(d, t);
    } else if (c == &SNull) {
        dput(d, "null");
    } else if (c == &SArray || c == &SMutableArray) {
        dput(d, c == &SArray ? "[" : "M[");
        for (size_t i = 0; i < o->n; i++) {
            if (i) dput(d, ",");
            describe(d, o->items[i]);
        }
        dput(d, "]");
    } else if (c == &SDictionary) {
        dput(d, "{");
        for (size_t i = 0; i < o->n; i++) {
            if (i) dput(d, ",");
            describe(d, o->keys[i]);
            dput(d, ":");
            describe(d, o->items[i]);
        }
        dput(d, "}");
    } else if (c == &SPerson) {
        snprintf(t, sizeof t, "Person{age=%lld,score=%.17g,ratio=%.9g,flag=%d,blob=", (long long)o->age,
                 o->score, (double)o->ratio, o->flag);
        dput(d, t);
        for (size_t i = 0; i < o->blob_n; i++) {
            snprintf(t, sizeof t, "%02x", o->blob[i]);
            dput(d, t);
        }
        dput(d, ",name=");
        describe(d, o->name);
        dput(d, ",friend=");
        describe(d, o->friend_);
        dput(d, ",tags=");
        describe(d, o->tags);
        dput(d, ",weird=");
        describe(d, o->gadget);
        dput(d, "}");
    } else {
        snprintf(t, sizeof t, "%s{%lld}", c->name, (long long)o->age);
        dput(d, t);
    }
    d->depth--;
}

char *s_describe(sobj *o) {
    dbuf d = {0};
    dput(&d, "");
    describe(&d, o);
    return d.p;
}
