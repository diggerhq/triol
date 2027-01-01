/* TEST CONFIGURATION ONLY. A minimal stand-in for the objc runtime and N02's
 * NSNumber / NSString / NSArray / NSNull, implementing include/tk_rt.h so the N06
 * core can be tested before those land. Tirol-original, Apache-2.0. Not shipped.
 *
 * Objects are a Class pointer followed by ivars. Nothing is freed (no refcounting):
 * memory checks in the tests cover the core's own allocations only. */
#include "stub_rt.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct method { struct method *next; SEL sel; IMP imp; const char *types; } method;
typedef struct ivar { struct ivar *next; char *name; char type; long off; } ivar;
struct tk_class {
    const char *name;
    Class super;
    method *imethods, *cmethods;
    ivar *ivars;
    long size;
    Class next_class;
};
struct tk_object { Class isa; };

static Class classes;

/* ---- selectors */
typedef struct selent { struct selent *next; char *name; } selent;
static selent *sels;
SEL tk_sel(const char *name) {
    for (selent *s = sels; s; s = s->next)
        if (!strcmp(s->name, name)) return s->name;
    selent *s = calloc(1, sizeof *s);
    s->name = strdup(name);
    s->next = sels;
    sels = s;
    return s->name;
}

Class tk_object_getClass(id o) { return o ? o->isa : 0; }
Class tk_object_setClass(id o, Class c) { Class old = o->isa; o->isa = c; return old; }
const char *tk_class_getName(Class c) { return c ? c->name : "nil"; }
Class tk_class_getSuperclass(Class c) { return c->super; }
Class tk_getClass(const char *name) {
    for (Class c = classes; c; c = c->next_class)
        if (!strcmp(c->name, name)) return c;
    return 0;
}
static IMP lookup(method *(*list)(Class), Class c, SEL sel, const char **types) {
    for (; c; c = c->super)
        for (method *m = list(c); m; m = m->next)
            if (m->sel == sel) { if (types) *types = m->types; return m->imp; }
    return 0;
}
static method *ilist(Class c) { return c->imethods; }
static method *clist(Class c) { return c->cmethods; }
IMP tk_class_getMethod(Class c, SEL sel, const char **types) { return lookup(ilist, c, sel, types); }
IMP tk_class_getClassMethod(Class c, SEL sel, const char **types) { return lookup(clist, c, sel, types); }
static int add(method **list, SEL sel, IMP imp, const char *types) {
    for (method *m = *list; m; m = m->next)
        if (m->sel == sel) return 0;
    method *m = calloc(1, sizeof *m);
    m->sel = sel; m->imp = imp; m->types = types; m->next = *list;
    *list = m;
    return 1;
}
int tk_class_addMethod(Class c, SEL sel, IMP imp, const char *types) { return add(&c->imethods, sel, imp, types); }
int stub_addClassMethod(Class c, const char *sel, IMP imp, const char *types) { return add(&c->cmethods, tk_sel(sel), imp, types); }
Class tk_allocateClassPair(Class super, const char *name) {
    if (tk_getClass(name)) return 0;
    Class c = calloc(1, sizeof *c);
    c->name = strdup(name);
    c->super = super;
    c->size = super ? super->size : (long)sizeof(struct tk_object);
    return c;
}
void tk_registerClassPair(Class c) { c->next_class = classes; classes = c; }
long tk_class_getIvar(Class c, const char *name, char *type) {
    for (; c; c = c->super)
        for (ivar *v = c->ivars; v; v = v->next)
            if (!strcmp(v->name, name)) { if (type) *type = v->type; return v->off; }
    return -1;
}
Class tk_class_message(id o) {
    const char *t;
    SEL s = tk_sel("class");
    IMP imp = tk_class_getMethod(o->isa, s, &t);
    return imp ? ((Class (*)(id, SEL))imp)(o, s) : o->isa;
}

static long type_size(char t) {
    switch (t) {
    case 'c': case 'C': case 'B': return 1;
    case 's': case 'S': return 2;
    case 'i': case 'I': case 'f': return 4;
    default: return 8;
    }
}
Class stub_class(const char *name, Class super, const char *ivars) {
    Class c = tk_allocateClassPair(super, name);
    /* ivars: "name:t,name:t" */
    const char *p = ivars ? ivars : "";
    while (*p) {
        const char *colon = strchr(p, ':');
        ivar *v = calloc(1, sizeof *v);
        v->name = strndup(p, (size_t)(colon - p));
        v->type = colon[1];
        long sz = type_size(v->type);
        c->size = (c->size + sz - 1) / sz * sz;
        v->off = c->size;
        c->size += sz;
        v->next = c->ivars;
        c->ivars = v;
        p = colon + 2;
        if (*p == ',') p++;
    }
    tk_registerClassPair(c);
    return c;
}
id stub_new(Class c) {
    id o = calloc(1, (size_t)c->size);
    o->isa = c;
    return o;
}
void *stub_ivar(id o, const char *name) {
    long off = tk_class_getIvar(o->isa, name, 0);
    return off < 0 ? 0 : (char *)o + off;
}

/* ---- values */
static Class cNumber, cString, cArray, cNull;
static void values_init(void) {
    if (cNumber) return;
    cNumber = stub_class("__NSCFNumber", 0, 0);
    cString = stub_class("__NSCFString", 0, 0);
    cArray = stub_class("__NSArrayI", 0, 0);
    cNull = stub_class("NSNull", 0, 0);
}
typedef struct { struct tk_object h; char type; long long ll; double d; } num;
typedef struct { struct tk_object h; char *s; } str;
typedef struct { struct tk_object h; size_t n; id *items; } arr;

static id mknum(char t, long long ll, double d) {
    values_init();
    num *n = calloc(1, sizeof *n);
    n->h.isa = cNumber; n->type = t; n->ll = ll; n->d = d;
    return (id)n;
}
id tk_num_ll(long long v) { return mknum('q', v, (double)v); }
id tk_num_d(double v) { return mknum('d', (long long)v, v); }
id tk_num_b(int v) { return mknum('B', v != 0, v != 0); }
int tk_is_num(id v) { values_init(); return v && v->isa == cNumber; }
char tk_num_type(id v) { return ((num *)v)->type; }
long long tk_num_ll_value(id v) { return ((num *)v)->ll; }
double tk_num_d_value(id v) { return ((num *)v)->d; }
id tk_str(const char *s) {
    values_init();
    str *o = calloc(1, sizeof *o);
    o->h.isa = cString; o->s = strdup(s);
    return (id)o;
}
int tk_is_str(id v) { values_init(); return v && v->isa == cString; }
const char *tk_str_utf8(id v) { return ((str *)v)->s; }
id tk_arr(tk_size n, const id *items) {
    values_init();
    arr *a = calloc(1, sizeof *a);
    a->h.isa = cArray; a->n = n;
    a->items = calloc(n ? n : 1, sizeof(id));
    for (size_t i = 0; i < n; i++) {
        if (!items[i]) { fprintf(stderr, "stub: nil in array\n"); abort(); }
        a->items[i] = items[i];
    }
    return (id)a;
}
int tk_is_arr(id v) { values_init(); return v && v->isa == cArray; }
tk_size tk_arr_count(id v) { return ((arr *)v)->n; }
id tk_arr_at(id v, tk_size i) { return ((arr *)v)->items[i]; }
id tk_null(void) {
    static id null;
    values_init();
    if (!null) { null = calloc(1, sizeof(struct tk_object)); null->isa = cNull; }
    return null;
}
int tk_is_null(id v) { values_init(); return v && v->isa == cNull; }

int tk_is_equal(id a, id b) {
    if (a == b) return 1;
    if (!a || !b) return 0;
    if (tk_is_num(a) && tk_is_num(b)) return tk_compare(a, b) == 0;
    if (tk_is_str(a) && tk_is_str(b)) return !strcmp(tk_str_utf8(a), tk_str_utf8(b));
    if (tk_is_arr(a) && tk_is_arr(b)) {
        if (tk_arr_count(a) != tk_arr_count(b)) return 0;
        for (size_t i = 0; i < tk_arr_count(a); i++)
            if (!tk_is_equal(tk_arr_at(a, i), tk_arr_at(b, i))) return 0;
        return 1;
    }
    return 0;
}
int tk_compare(id a, id b) {
    if (tk_is_num(a) && tk_is_num(b)) {
        num *x = (num *)a, *y = (num *)b;
        if (x->type != 'd' && y->type != 'd') return x->ll < y->ll ? -1 : x->ll > y->ll;
        return x->d < y->d ? -1 : x->d > y->d;
    }
    if (tk_is_str(a) && tk_is_str(b)) {
        int c = strcmp(tk_str_utf8(a), tk_str_utf8(b));
        return c < 0 ? -1 : c > 0;
    }
    return 2;
}
typedef struct { char *p; size_t n, cap; } sbuf;
static void sput(sbuf *b, const char *s) {
    size_t k = strlen(s);
    if (b->n + k + 1 > b->cap) {
        b->cap = (b->n + k + 1) * 2;
        char *q = malloc(b->cap);   /* malloc/free only, so counting wrappers balance */
        if (b->p) memcpy(q, b->p, b->n);
        free(b->p);
        b->p = q;
    }
    memcpy(b->p + b->n, s, k + 1);
    b->n += k;
}
static void describe_into(sbuf *f, id v, int indent) {
    char t[64];
    if (!v) { sput(f, "(null)"); return; }
    if (tk_is_num(v)) {
        num *n = (num *)v;
        if (n->type == 'd') {
            for (int p = 1; p <= 17; p++) { snprintf(t, sizeof t, "%.*g", p, n->d); if (strtod(t, 0) == n->d) break; }
        } else snprintf(t, sizeof t, "%lld", n->ll);
        sput(f, t);
        return;
    }
    if (tk_is_str(v)) { sput(f, tk_str_utf8(v)); return; }
    if (tk_is_null(v)) { sput(f, "<null>"); return; }
    if (tk_is_arr(v)) {
        sput(f, "(\n");
        for (size_t i = 0; i < tk_arr_count(v); i++) {
            snprintf(t, sizeof t, "%*s", (indent + 1) * 4, "");
            sput(f, t);
            describe_into(f, tk_arr_at(v, i), indent + 1);
            sput(f, i + 1 < tk_arr_count(v) ? ",\n" : "\n");
        }
        snprintf(t, sizeof t, "%*s)", indent * 4, "");
        sput(f, t);
        return;
    }
    sput(f, "<");
    sput(f, tk_class_getName(tk_class_message(v)));
    sput(f, ">");
}
char *tk_describe(id v) {
    sbuf b = {0};
    sput(&b, "");
    describe_into(&b, v, 0);
    return b.p;
}

/* ---- exceptions and unsupported traps */
static tk_exception_handler handler;
char stub_last_exception[512];
int stub_exceptions;
void tk_set_exception_handler(tk_exception_handler h) { handler = h; }
void tk_raise(const char *name, const char *reason) {
    stub_exceptions++;
    snprintf(stub_last_exception, sizeof stub_last_exception, "%s: %s", name, reason);
    if (handler) { handler(name, reason); return; }
    fprintf(stderr, "uncaught %s\n", stub_last_exception);
    abort();
}
char stub_last_unsupported[64];
int stub_unsupported;
void tk_unsupported(const char *what) {
    stub_unsupported++;
    snprintf(stub_last_unsupported, sizeof stub_last_unsupported, "%s", what);
}
