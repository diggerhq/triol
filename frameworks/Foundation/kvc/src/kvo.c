/* Key-value observing. Tirol-original, Apache-2.0.
 *
 * Observing key k of an instance of class C changes the instance's isa to a
 * runtime-created subclass NSKVONotifying_C (isa swizzling). That subclass
 * overrides -setK: with a setter that brackets the original in
 * -willChangeValueForKey: / -didChangeValueForKey:, and overrides -class to keep
 * reporting C. This is the publicly observable Apple design (class name, the -class
 * lie, object_getClass showing the subclass); the code is original.
 *
 * Registrations form chains. An observation of "a.b.c" on X is a root link on X for
 * key a, a link on X.a for key b and a link on X.a.b for key c, all sharing one sink
 * (the observer). When a link's value changes, the links below it move to the new
 * value. Dependent keys (+keyPathsForValuesAffecting<Key>) are link chains whose
 * sink is a will/did pair on the owner; they are shared per (object, key) so that
 * one change produces one notification however many observers there are.
 *
 * Not implemented (trap as unsupported): to-many change kinds (insertion, removal,
 * replacement) and -mutableArrayValueForKey:. Single vCPU, no locking: the guest
 * profile runs one thread. */
#include "internal.h"

void tk_kvc_call_setter(id obj, SEL sel, IMP imp, char t, id v);

typedef struct sink sink;
typedef struct link link;

struct sink {                /* who hears about a change */
    int refs;
    int is_dep;
    /* external observation */
    id object, observer;
    char *keyPath;
    int options;
    void *context;
    id *olds; tk_size nold, capold;  /* stack of snapshots between will and did */
    /* dependency: will/did on (owner, key) */
    id owner;
    char *dep_key;
};

struct link {                /* one key of one chain on one object */
    link *next;              /* in the owning object's list */
    id object;
    char *key, *rest;
    sink *sink;
    id child;                /* current value of key, when rest != NULL */
    link *below;             /* the link on child for rest */
    struct dep *dep;         /* shared dependency chains for (object, key) */
};

typedef struct dep {         /* dependency chains for one (object, key) */
    struct dep *next;
    char *key;
    int refs;
    sink *sink;
    link **roots; tk_size nroots;
} dep;

typedef struct info {        /* side table entry per observed object */
    struct info *next;
    id object;
    link *links;
    dep *deps;
    int external;            /* external observations rooted here */
} info;

static info *infos;

static info *find_info(id obj, int create) {
    for (info *i = infos; i; i = i->next)
        if (i->object == obj) return i;
    if (!create) return 0;
    info *i = tk_xalloc(sizeof *i);
    i->object = obj;
    i->next = infos;
    infos = i;
    return i;
}

int tk_kvo_is_observed(id obj) {
    info *i = find_info(obj, 0);
    return i && i->links;
}

int tk_observation_count(id obj) {
    info *i = find_info(obj, 0);
    return i ? i->external : 0;
}

/* ---- class-level questions */

static char *capitalized(const char *prefix, const char *key, const char *suffix) {
    tk_buf b = {0};
    tk_buf_puts(&b, prefix);
    tk_buf_putc(&b, key[0] >= 'a' && key[0] <= 'z' ? (char)(key[0] - 32) : key[0]);
    if (key[0]) tk_buf_puts(&b, key + 1);
    tk_buf_puts(&b, suffix);
    return tk_buf_take(&b);
}

static Class original_class(id obj) { return tk_class_message(obj); }

int tk_kvo_auto_notifies(id obj, const char *key) {
    Class c = original_class(obj);
    const char *types;
    char *name = capitalized("automaticallyNotifiesObserversOf", key, "");
    SEL s = tk_sel(name);
    free(name);
    IMP imp = tk_class_getClassMethod(c, s, &types);
    if (imp) return ((_Bool (*)(Class, SEL))imp)(c, s);
    s = tk_sel("automaticallyNotifiesObserversForKey:");
    imp = tk_class_getClassMethod(c, s, &types);
    if (imp) return ((_Bool (*)(Class, SEL, const char *))imp)(c, s, key);
    return 1;
}

static id affecting_paths(id obj, const char *key) {
    Class c = original_class(obj);
    const char *types;
    char *name = capitalized("keyPathsForValuesAffecting", key, "");
    SEL s = tk_sel(name);
    free(name);
    IMP imp = tk_class_getClassMethod(c, s, &types);
    if (imp) return ((id (*)(Class, SEL))imp)(c, s);
    s = tk_sel("keyPathsForValuesAffectingValueForKey:");
    imp = tk_class_getClassMethod(c, s, &types);
    if (imp) return ((id (*)(Class, SEL, const char *))imp)(c, s, key);
    return nil;
}

/* ---- isa swizzling */

typedef struct kvo_class {
    struct kvo_class *next;
    Class cls, original;
    SEL *sels; char **keys; tk_size n, cap;  /* overridden setter -> key */
} kvo_class;
static kvo_class *kvo_classes;

static kvo_class *kvo_class_of(Class cls) {
    for (kvo_class *k = kvo_classes; k; k = k->next)
        if (k->cls == cls) return k;
    return 0;
}

static const char *key_for_setter(id self, SEL cmd, Class *orig) {
    for (Class c = tk_object_getClass(self); c; c = tk_class_getSuperclass(c)) {
        kvo_class *k = kvo_class_of(c);
        if (!k) continue;
        for (tk_size i = 0; i < k->n; i++)
            if (k->sels[i] == cmd) { *orig = k->original; return k->keys[i]; }
    }
    return 0;
}

static void notify_set(id self, SEL cmd, char t, id boxed, const void *raw) {
    Class orig;
    const char *key = key_for_setter(self, cmd, &orig);
    const char *types;
    IMP imp = tk_class_getMethod(orig, cmd, &types);
    tk_willChangeValueForKey(self, key);
    switch (t) { /* call the original with the caller's exact argument */
    case '@': ((void (*)(id, SEL, id))imp)(self, cmd, boxed); break;
    case 'i': ((void (*)(id, SEL, int))imp)(self, cmd, *(const int *)raw); break;
    case 'q': ((void (*)(id, SEL, long long))imp)(self, cmd, *(const long long *)raw); break;
    case 'B': ((void (*)(id, SEL, _Bool))imp)(self, cmd, *(const _Bool *)raw); break;
    case 'f': ((void (*)(id, SEL, float))imp)(self, cmd, *(const float *)raw); break;
    case 'd': ((void (*)(id, SEL, double))imp)(self, cmd, *(const double *)raw); break;
    }
    tk_didChangeValueForKey(self, key);
}

static void set_obj(id s, SEL c, id v) { notify_set(s, c, '@', v, 0); }
static void set_int(id s, SEL c, int v) { notify_set(s, c, 'i', nil, &v); }
static void set_ll(id s, SEL c, long long v) { notify_set(s, c, 'q', nil, &v); }
static void set_bool(id s, SEL c, _Bool v) { notify_set(s, c, 'B', nil, &v); }
static void set_float(id s, SEL c, float v) { notify_set(s, c, 'f', nil, &v); }
static void set_double(id s, SEL c, double v) { notify_set(s, c, 'd', nil, &v); }

static Class report_class(id self, SEL cmd) {
    (void)cmd;
    Class c = tk_object_getClass(self);
    kvo_class *k = kvo_class_of(c);
    return k ? k->original : c;
}

static kvo_class *ensure_swizzled(id obj) {
    Class cur = tk_object_getClass(obj);
    kvo_class *k = kvo_class_of(cur);
    if (k) return k;
    char *name = tk_concat3("NSKVONotifying_", tk_class_getName(cur), "");
    Class sub = tk_getClass(name);
    if (!sub) {
        sub = tk_allocateClassPair(cur, name);
        tk_class_addMethod(sub, tk_sel("class"), (IMP)report_class, "#@:");
        tk_registerClassPair(sub);
    }
    free(name);
    k = kvo_class_of(sub);
    if (!k) {
        k = tk_xalloc(sizeof *k);
        k->cls = sub;
        k->original = cur;
        k->next = kvo_classes;
        kvo_classes = k;
    }
    tk_object_setClass(obj, sub);
    return k;
}

static void override_setter(id obj, const char *key) {
    kvo_class *k = ensure_swizzled(obj);
    char *name = capitalized("set", key, ":");
    SEL sel = tk_sel(name);
    free(name);
    for (tk_size i = 0; i < k->n; i++)
        if (k->sels[i] == sel) return;
    const char *types;
    IMP orig = tk_class_getMethod(k->original, sel, &types);
    if (!orig || !tk_kvo_auto_notifies(obj, key)) return;
    IMP imp = 0;
    switch (types[3]) {
    case '@': imp = (IMP)set_obj; break;
    case 'c': case 'C': case 's': case 'S': case 'i': case 'I': imp = (IMP)set_int; break;
    case 'l': case 'q': case 'L': case 'Q': imp = (IMP)set_ll; break;
    case 'B': imp = (IMP)set_bool; break;
    case 'f': imp = (IMP)set_float; break;
    case 'd': imp = (IMP)set_double; break;
    default: tk_unsupported("kvo_setter_type"); return;
    }
    tk_class_addMethod(k->cls, sel, imp, types);
    if (k->n == k->cap) {
        tk_size cap = k->cap ? k->cap * 2 : 4;
        k->sels = tk_grow(k->sels, k->n * sizeof(SEL), cap * sizeof(SEL));
        k->keys = tk_grow(k->keys, k->n * sizeof(char *), cap * sizeof(char *));
        k->cap = cap;
    }
    k->sels[k->n] = sel;
    k->keys[k->n++] = tk_strdup(key);
}

/* ---- links and dependencies */

static link *add_link(id obj, const char *path, sink *s);
static void remove_link(link *l);

static void dep_acquire(link *l) {
    info *inf = find_info(l->object, 1);
#ifndef TK_MUTANT_UNSHARED_DEPS
    for (dep *d = inf->deps; d; d = d->next)
        if (tk_streq(d->key, l->key)) { d->refs++; l->dep = d; return; }
#endif
    id paths = affecting_paths(l->object, l->key);
    if (!paths || !tk_arr_count(paths)) return;
    dep *d = tk_xalloc(sizeof *d);
    d->key = tk_strdup(l->key);
    d->refs = 1;
    d->sink = tk_xalloc(sizeof *d->sink);
    d->sink->refs = 1;
    d->sink->is_dep = 1;
    d->sink->owner = l->object;
    d->sink->dep_key = d->key;
    d->next = inf->deps;
    inf->deps = d;
    l->dep = d;
    d->nroots = tk_arr_count(paths);
    d->roots = tk_xalloc(d->nroots * sizeof(link *));
    for (tk_size i = 0; i < d->nroots; i++)
        d->roots[i] = add_link(l->object, tk_str_utf8(tk_arr_at(paths, i)), d->sink);
}

static void dep_release(link *l) {
    dep *d = l->dep;
    if (!d || --d->refs) return;
    info *inf = find_info(l->object, 0);
    for (dep **pp = &inf->deps; *pp; pp = &(*pp)->next)
        if (*pp == d) { *pp = d->next; break; }
    for (tk_size i = 0; i < d->nroots; i++) remove_link(d->roots[i]);
    free(d->roots);
    free(d->sink);
    free(d->key);
    free(d);
}

static link *add_link(id obj, const char *path, sink *s) {
    if (!obj || tk_is_null(obj)) return 0;
    if (tk_is_arr(obj)) { tk_unsupported("kvo_observe_array"); return 0; }
    tk_size n = 0;
    while (path[n] && path[n] != '.') n++;
    link *l = tk_xalloc(sizeof *l);
    l->object = obj;
    l->key = tk_strndup(path, n);
    l->rest = path[n] ? tk_strdup(path + n + 1) : 0;
    l->sink = s;
    s->refs++;
    override_setter(obj, l->key);
    info *inf = find_info(obj, 1);
    link **tail = &inf->links;   /* append: notifications go out in registration order */
    while (*tail) tail = &(*tail)->next;
    *tail = l;
    dep_acquire(l);
    if (l->rest) {
        l->child = tk_valueForKey(obj, l->key);
        l->below = add_link(l->child, l->rest, s);
    }
    return l;
}

static void sink_release(sink *s) {
    if (--s->refs) return;
    free(s->keyPath);
    free(s->olds);
    free(s);
}

static void remove_link(link *l) {
    if (!l) return;
    remove_link(l->below);
    dep_release(l);
    info *inf = find_info(l->object, 0);
    for (link **pp = &inf->links; *pp; pp = &(*pp)->next)
        if (*pp == l) { *pp = l->next; break; }
    sink_release(l->sink);
    free(l->key);
    free(l->rest);
    free(l);
}

/* ---- delivery */

static void deliver(sink *s, id old_value, id new_value, int prior) {
    tk_change c = {TK_KVO_SETTING, nil, nil, prior};
    if (s->options & TK_KVO_OLD) c.old_value = old_value ? old_value : tk_null();
    if ((s->options & TK_KVO_NEW) && !prior) c.new_value = new_value ? new_value : tk_null();
    const char *types;
    SEL sel = tk_sel("observeValueForKeyPath:ofObject:change:context:");
    IMP imp = tk_class_getMethod(tk_object_getClass(s->observer), sel, &types);
    if (!imp) {
        tk_raise("NSInternalInconsistencyException",
                 "An -observeValueForKeyPath:ofObject:change:context: message was received but not handled.");
        return;
    }
    ((tk_observe_imp)imp)(s->observer, sel, s->keyPath, s->object, &c, s->context);
}

static void sink_will(sink *s) {
    if (s->is_dep) { tk_willChangeValueForKey(s->owner, s->dep_key); return; }
    s->refs++; /* an observer removed between will and did still gets its did */
    id old = tk_valueForKeyPath(s->object, s->keyPath);
    if (s->nold == s->capold) {
        tk_size cap = s->capold ? s->capold * 2 : 4;
        s->olds = tk_grow(s->olds, s->nold * sizeof(id), cap * sizeof(id));
        s->capold = cap;
    }
    s->olds[s->nold++] = old;
    if (s->options & TK_KVO_PRIOR) deliver(s, old, nil, 1);
}

static void sink_did(sink *s) {
    if (s->is_dep) { tk_didChangeValueForKey(s->owner, s->dep_key); return; }
    if (!s->nold) return;  /* did without will: Apple logs and ignores */
    id old = s->olds[--s->nold];
    id now = tk_valueForKeyPath(s->object, s->keyPath);
    deliver(s, old, now, 0);
#ifdef TK_MUTANT_DOUBLE_NOTIFY
    deliver(s, old, now, 0);
#endif
    sink_release(s);
}

/* Snapshot the links for key first: observers may add or remove during delivery. */
static tk_size collect(id obj, const char *key, link ***out) {
    info *inf = find_info(obj, 0);
    tk_size n = 0;
    for (link *l = inf ? inf->links : 0; l; l = l->next)
        if (tk_streq(l->key, key)) n++;
    *out = n ? tk_xalloc(n * sizeof(link *)) : 0;
    n = 0;
    for (link *l = inf ? inf->links : 0; l; l = l->next)
        if (tk_streq(l->key, key)) { (*out)[n++] = l; l->sink->refs++; }
    return n;
}

void tk_willChangeValueForKey(id obj, const char *key) {
    link **ls;
    tk_size n = collect(obj, key, &ls);
    for (tk_size i = 0; i < n; i++) { sink_will(ls[i]->sink); sink_release(ls[i]->sink); }
    free(ls);
}

static int still_linked(id obj, link *l) {
    info *inf = find_info(obj, 0);
    for (link *x = inf ? inf->links : 0; x; x = x->next)
        if (x == l) return 1;
    return 0;
}

void tk_didChangeValueForKey(id obj, const char *key) {
    link **ls;
    tk_size n = collect(obj, key, &ls);
    for (tk_size i = 0; i < n; i++) {
        link *l = ls[i];
        sink *s = l->sink;
        if (still_linked(obj, l) && l->rest) {   /* move the chain below to the new value */
            id now = tk_valueForKey(obj, l->key);
            if (now != l->child) {
                remove_link(l->below);
                l->child = now;
                l->below = add_link(now, l->rest, s);
            }
        }
        sink_did(s);
        sink_release(s);
    }
    free(ls);
}

/* ---- public registration */

void tk_addObserver(id obj, id observer, const char *keyPath, int options, void *context) {
    if (!obj) return;
    sink *s = tk_xalloc(sizeof *s);
    s->refs = 1;
    s->object = obj;
    s->observer = observer;
    s->keyPath = tk_strdup(keyPath);
    s->options = options;
    s->context = context;
    if (!add_link(obj, keyPath, s)) { sink_release(s); return; }
    find_info(obj, 1)->external++;
    sink_release(s);
    if (options & TK_KVO_INITIAL) {
        int saved = s->options;
        s->options &= ~TK_KVO_OLD; /* the initial notification carries no old value */
        deliver(s, nil, tk_valueForKeyPath(obj, keyPath), 0);
        s->options = saved;
    }
}

int tk_removeObserver(id obj, id observer, const char *keyPath, void *context) {
    info *inf = find_info(obj, 0);
    link *found = 0;
    for (link *l = inf ? inf->links : 0; l; l = l->next) {
        sink *s = l->sink;
        /* the most recent matching root link wins, as documented for Apple's API */
        if (!s->is_dep && s->object == obj && s->observer == observer &&
            tk_streq(s->keyPath, keyPath) && (!context || s->context == context)) {
            tk_size n = 0;
            while (keyPath[n] && keyPath[n] != '.') n++;
            if (tk_strneq(l->key, keyPath, n) && l->key[n] == 0) found = l;
        }
    }
    if (!found) {
        char *r = tk_concat3("Cannot remove an observer for the key path \"", keyPath,
                             "\" because it is not registered as an observer.");
        tk_raise("NSRangeException", r);
        free(r);
        return 0;
    }
    remove_link(found);
    inf->external--;
    return 1;
}
