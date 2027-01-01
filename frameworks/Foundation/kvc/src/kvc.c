/* Key-value coding. Tirol-original, Apache-2.0.
 *
 * Follows the search order Apple documents in "Accessor Search Patterns"
 * (Key-Value Coding Programming Guide):
 *   get:  -getKey, -key, -isKey, -_getKey, -_key; then, when
 *         +accessInstanceVariablesDirectly is YES, ivars _key, _isKey, key, isKey;
 *         then -valueForUndefinedKey:.
 *   set:  -setKey:, -_setKey:; then ivars _key, _isKey, key, isKey; then
 *         -setValue:forUndefinedKey:. nil for a scalar goes to -setNilValueForKey:.
 * The collection proxies (countOfKey / objectInKeyAtIndex:, mutableArrayValueForKey:)
 * are not implemented and trap as unsupported. */
#include "internal.h"

static char *cap_key(const char *prefix, const char *key, const char *suffix) {
    tk_buf b = {0};
    tk_buf_puts(&b, prefix);
    if (*prefix && key[0] >= 'a' && key[0] <= 'z') {
        tk_buf_putc(&b, (char)(key[0] - 32));
        tk_buf_puts(&b, key + 1);
    } else {
        tk_buf_puts(&b, key);
    }
    tk_buf_puts(&b, suffix);
    return tk_buf_take(&b);
}

static id box_raw(const void *p, char t) {
    switch (t) {
    case '@': return *(id const *)p;
    case 'c': return tk_num_ll(*(const signed char *)p);
    case 'C': return tk_num_ll(*(const unsigned char *)p);
    case 's': return tk_num_ll(*(const short *)p);
    case 'S': return tk_num_ll(*(const unsigned short *)p);
    case 'i': return tk_num_ll(*(const int *)p);
    case 'I': return tk_num_ll(*(const unsigned *)p);
    case 'l': case 'q': return tk_num_ll(*(const long long *)p);
    case 'L': case 'Q': return tk_num_ll((long long)*(const unsigned long long *)p);
    case 'B': return tk_num_b(*(const _Bool *)p);
    case 'f': return tk_num_d(*(const float *)p);
    case 'd': return tk_num_d(*(const double *)p);
    }
    tk_unsupported("kvc_value_type");
    return nil;
}

/* -intValue / -doubleValue of a string: optional sign, digits, optional fraction. */
static double str_double(const char *s) {
    while (*s == ' ') s++;
    int neg = *s == '-';
    if (*s == '-' || *s == '+') s++;
    long long m = 0;
    int ex = 0;
    while (*s >= '0' && *s <= '9') m = m * 10 + (*s++ - '0');
    if (*s == '.')
        for (s++; *s >= '0' && *s <= '9'; s++) { m = m * 10 + (*s - '0'); ex--; }
    double v = (double)m, p10 = 1;
    while (ex++ < 0) p10 *= 10;
    v /= p10;
    return neg ? -v : v;
}
static long long unbox_ll(id v) {
    if (tk_is_num(v)) return tk_num_type(v) == 'd' ? (long long)tk_num_d_value(v) : tk_num_ll_value(v);
    if (tk_is_str(v)) return (long long)str_double(tk_str_utf8(v));
    tk_unsupported("kvc_unbox_object");
    return 0;
}
static double unbox_d(id v) {
    if (tk_is_num(v)) return tk_num_d_value(v);
    if (tk_is_str(v)) return str_double(tk_str_utf8(v));
    tk_unsupported("kvc_unbox_object");
    return 0;
}

static void store_raw(void *p, char t, id v) {
    switch (t) {
    case '@': *(id *)p = v; return;
    case 'c': *(signed char *)p = (signed char)unbox_ll(v); return;
    case 'C': *(unsigned char *)p = (unsigned char)unbox_ll(v); return;
    case 's': *(short *)p = (short)unbox_ll(v); return;
    case 'S': *(unsigned short *)p = (unsigned short)unbox_ll(v); return;
    case 'i': *(int *)p = (int)unbox_ll(v); return;
    case 'I': *(unsigned *)p = (unsigned)unbox_ll(v); return;
    case 'l': case 'q': *(long long *)p = unbox_ll(v); return;
    case 'L': case 'Q': *(unsigned long long *)p = (unsigned long long)unbox_ll(v); return;
    case 'B': *(_Bool *)p = unbox_ll(v) != 0; return;
    case 'f': *(float *)p = (float)unbox_d(v); return;
    case 'd': *(double *)p = unbox_d(v); return;
    }
    tk_unsupported("kvc_value_type");
}

static id call_getter(id obj, SEL sel, IMP imp, char t) {
    switch (t) {
    case '@': return ((id (*)(id, SEL))imp)(obj, sel);
    case 'c': { signed char r = ((signed char (*)(id, SEL))imp)(obj, sel); return box_raw(&r, t); }
    case 'C': { unsigned char r = ((unsigned char (*)(id, SEL))imp)(obj, sel); return box_raw(&r, t); }
    case 's': { short r = ((short (*)(id, SEL))imp)(obj, sel); return box_raw(&r, t); }
    case 'S': { unsigned short r = ((unsigned short (*)(id, SEL))imp)(obj, sel); return box_raw(&r, t); }
    case 'i': { int r = ((int (*)(id, SEL))imp)(obj, sel); return box_raw(&r, t); }
    case 'I': { unsigned r = ((unsigned (*)(id, SEL))imp)(obj, sel); return box_raw(&r, t); }
    case 'l': case 'q': { long long r = ((long long (*)(id, SEL))imp)(obj, sel); return box_raw(&r, t); }
    case 'L': case 'Q': { unsigned long long r = ((unsigned long long (*)(id, SEL))imp)(obj, sel); return box_raw(&r, t); }
    case 'B': { _Bool r = ((_Bool (*)(id, SEL))imp)(obj, sel); return box_raw(&r, t); }
    case 'f': { float r = ((float (*)(id, SEL))imp)(obj, sel); return box_raw(&r, t); }
    case 'd': { double r = ((double (*)(id, SEL))imp)(obj, sel); return box_raw(&r, t); }
    }
    tk_unsupported("kvc_value_type");
    return nil;
}

/* Calls a one-argument setter IMP. Shared with KVO's notifying setters. */
void tk_kvc_call_setter(id obj, SEL sel, IMP imp, char t, id v) {
    switch (t) {
    case '@': ((void (*)(id, SEL, id))imp)(obj, sel, v); return;
    case 'c': case 'C': case 's': case 'S': case 'i': case 'I':
        ((void (*)(id, SEL, int))imp)(obj, sel, (int)unbox_ll(v)); return;
    case 'l': case 'q': case 'L': case 'Q':
        ((void (*)(id, SEL, long long))imp)(obj, sel, unbox_ll(v)); return;
    case 'B': ((void (*)(id, SEL, _Bool))imp)(obj, sel, unbox_ll(v) != 0); return;
    case 'f': ((void (*)(id, SEL, float))imp)(obj, sel, (float)unbox_d(v)); return;
    case 'd': ((void (*)(id, SEL, double))imp)(obj, sel, unbox_d(v)); return;
    }
    tk_unsupported("kvc_value_type");
}

static int access_ivars(Class cls) {
    const char *types;
    SEL s = tk_sel("accessInstanceVariablesDirectly");
    IMP imp = tk_class_getClassMethod(cls, s, &types);
    if (!imp) return 1; /* NSObject's default is YES */
    return ((_Bool (*)(Class, SEL))imp)(cls, s);
}

static void raise_key(id obj, const char *what, const char *key) {
    tk_buf b = {0};
    tk_buf_puts(&b, "[<");
    tk_buf_puts(&b, tk_class_getName(tk_class_message(obj)));
    tk_buf_puts(&b, "> ");
    tk_buf_puts(&b, what);
    tk_buf_puts(&b, "]: this class is not key value coding-compliant for the key ");
    tk_buf_puts(&b, key);
    tk_buf_puts(&b, ".");
    char *r = tk_buf_take(&b);
    tk_raise("NSUndefinedKeyException", r);
    free(r);
}

static id map_array(id arr, const char *key, int path) {
    tk_vec out = {0};
    tk_size n = tk_arr_count(arr);
    for (tk_size i = 0; i < n; i++) {
        id e = tk_arr_at(arr, i);
        id v = path ? tk_valueForKeyPath(e, key) : tk_valueForKey(e, key);
        tk_vec_push(&out, v ? v : tk_null());
    }
    id r = tk_arr(out.n, out.p);
    free(out.p);
    return r;
}

id tk_valueForKey(id obj, const char *key) {
    if (!obj || tk_is_null(obj)) return nil; /* NSArray maps NSNull elements to NSNull */
    if (!key || !*key) { raise_key(obj, "valueForUndefinedKey:", ""); return nil; }
    if (tk_is_arr(obj)) {
        if (key[0] == '@') return tk_valueForKeyPath(obj, key); /* NSArray forwards operators */
        return map_array(obj, key, 0);
    }
    Class cls = tk_object_getClass(obj);
    static const char *const pre[] = {"get", "", "is", "_get", "_"};
    for (int i = 0; i < 5; i++) {
        char *name = i == 1 ? tk_strdup(key) : i == 4 ? tk_concat3("_", key, "") : cap_key(pre[i], key, "");
        const char *types;
        SEL sel = tk_sel(name);
        free(name);
        IMP imp = tk_class_getMethod(cls, sel, &types);
        if (imp && types[1] == '@' && types[2] == ':' && types[3] == 0)
            return call_getter(obj, sel, imp, types[0]);
    }
    if (access_ivars(cls)) {
        static const char *const ip[] = {"_", "_is", "", "is"};
        for (int i = 0; i < 4; i++) {
            char *name = i == 2 ? tk_strdup(key) : i == 0 ? tk_concat3("_", key, "") : cap_key(ip[i], key, "");
            char t;
            long off = tk_class_getIvar(cls, name, &t);
            free(name);
            if (off >= 0) return box_raw((char *)obj + off, t);
        }
    }
    const char *types;
    SEL u = tk_sel("valueForUndefinedKey:");
    IMP imp = tk_class_getMethod(cls, u, &types);
    if (imp) return ((id (*)(id, SEL, const char *))imp)(obj, u, key);
    raise_key(obj, "valueForUndefinedKey:", key);
    return nil;
}

static void set_nil(id obj, const char *key) {
    const char *types;
    SEL s = tk_sel("setNilValueForKey:");
    IMP imp = tk_class_getMethod(tk_object_getClass(obj), s, &types);
    if (imp) { ((void (*)(id, SEL, const char *))imp)(obj, s, key); return; }
    tk_buf b = {0};
    tk_buf_puts(&b, "[<");
    tk_buf_puts(&b, tk_class_getName(tk_class_message(obj)));
    tk_buf_puts(&b, "> setNilValueForKey]: could not set nil as the value for the key ");
    tk_buf_puts(&b, key);
    tk_buf_puts(&b, ".");
    char *r = tk_buf_take(&b);
    tk_raise("NSInvalidArgumentException", r);
    free(r);
}

void tk_setValueForKey(id obj, id value, const char *key) {
    if (!obj) return;
    if (tk_is_arr(obj)) {
        for (tk_size i = 0; i < tk_arr_count(obj); i++) tk_setValueForKey(tk_arr_at(obj, i), value, key);
        return;
    }
    Class cls = tk_object_getClass(obj);
    static const char *const pre[] = {"set", "_set"};
    for (int i = 0; i < 2; i++) {
        char *name = cap_key(pre[i], key, ":");
        const char *types;
        SEL sel = tk_sel(name);
        free(name);
        IMP imp = tk_class_getMethod(cls, sel, &types);
        if (imp && types[0] == 'v' && types[1] == '@' && types[2] == ':' && types[3] && !types[4]) {
            if (!value && types[3] != '@') { set_nil(obj, key); return; }
            tk_kvc_call_setter(obj, sel, imp, types[3], value);
            return;
        }
    }
    if (access_ivars(cls)) {
        static const char *const ip[] = {"_", "_is", "", "is"};
        for (int i = 0; i < 4; i++) {
            char *name = i == 2 ? tk_strdup(key) : i == 0 ? tk_concat3("_", key, "") : cap_key(ip[i], key, "");
            char t;
            long off = tk_class_getIvar(cls, name, &t);
            free(name);
            if (off < 0) continue;
            if (!value && t != '@') { set_nil(obj, key); return; }
            /* KVC's direct ivar path notifies like an accessor would. */
            int notify = tk_kvo_is_observed(obj) && tk_kvo_auto_notifies(obj, key);
            if (notify) tk_willChangeValueForKey(obj, key);
            store_raw((char *)obj + off, t, value);
            if (notify) tk_didChangeValueForKey(obj, key);
            return;
        }
    }
    const char *types;
    SEL u = tk_sel("setValue:forUndefinedKey:");
    IMP imp = tk_class_getMethod(cls, u, &types);
    if (imp) { ((void (*)(id, SEL, id, const char *))imp)(obj, u, value, key); return; }
    raise_key(obj, "setValue:forUndefinedKey:", key);
}

/* ---- key paths and collection operators */

static id flatten(id arr, int distinct, int arrays) {
    tk_vec out = {0};
    for (tk_size i = 0; i < tk_arr_count(arr); i++) {
        id e = tk_arr_at(arr, i);
        tk_size m = arrays && tk_is_arr(e) ? tk_arr_count(e) : 1;
        for (tk_size j = 0; j < m; j++) {
            id x = arrays && tk_is_arr(e) ? tk_arr_at(e, j) : e;
            if (!x || (!arrays && tk_is_null(x))) continue;
            int dup = 0;
            for (tk_size k = 0; distinct && k < out.n && !dup; k++) dup = tk_is_equal(out.p[k], x);
            if (!dup) tk_vec_push(&out, x);
        }
    }
    id r = tk_arr(out.n, out.p);
    free(out.p);
    return r;
}

/* @sum and @avg return NSDecimalNumber on Apple platforms. This core returns an
 * integer NSNumber when the result is integral and a double otherwise, which prints
 * the same for the values tested. */
static id num_result(double v) {
    long long i = (long long)v;
    return (double)i == v ? tk_num_ll(i) : tk_num_d(v);
}

static id apply_operator(id coll, const char *op, tk_size oplen, const char *rest) {
    if (!tk_is_arr(coll)) { tk_unsupported("kvc_operator_non_array"); return nil; }
    if (tk_strneq(op, "@count", oplen) && oplen == 6) return tk_num_ll((long long)tk_arr_count(coll));
    if (!rest) { tk_raise("NSInvalidArgumentException", "collection operator needs a right key path"); return nil; }
    id vals = tk_valueForKeyPath(coll, rest);
    tk_size n = tk_arr_count(vals);
#define OP(s) (oplen == sizeof(s) - 1 && tk_strneq(op, s, oplen))
    if (OP("@sum") || OP("@avg")) {
        double sum = 0;
        tk_size cnt = 0;
        for (tk_size i = 0; i < n; i++) {
            id v = tk_arr_at(vals, i);
            if (tk_is_null(v)) continue;
            sum += unbox_d(v);
            cnt++;
        }
        if (OP("@sum")) return num_result(sum);
        return num_result(cnt ? sum / (double)cnt : 0);
    }
    if (OP("@max") || OP("@min")) {
        id best = nil;
        for (tk_size i = 0; i < n; i++) {
            id v = tk_arr_at(vals, i);
            if (tk_is_null(v)) continue;
            int c = best ? tk_compare(v, best) : 0;
            if (!best || (OP("@max") ? c == 1 : c == -1)) best = v;
        }
        return best;
    }
    if (OP("@unionOfObjects")) return flatten(vals, 0, 0);
    if (OP("@distinctUnionOfObjects")) return flatten(vals, 1, 0);
    if (OP("@unionOfArrays")) return flatten(vals, 0, 1);
    if (OP("@distinctUnionOfArrays")) return flatten(vals, 1, 1);
#undef OP
    tk_raise("NSInvalidArgumentException", "unknown collection operator");
    return nil;
}

id tk_valueForKeyPath(id obj, const char *path) {
    if (!obj) return nil;
    tk_size n = 0;
    while (path[n] && path[n] != '.') n++;
    const char *rest = path[n] ? path + n + 1 : 0;
    if (path[0] == '@') return apply_operator(obj, path, n, rest);
    if (!rest) return tk_valueForKey(obj, path);
    char *first = tk_strndup(path, n);
    id v = tk_valueForKey(obj, first);
    free(first);
    if (!v) return nil;
    return tk_valueForKeyPath(v, rest);
}

void tk_setValueForKeyPath(id obj, id value, const char *path) {
    tk_size n = 0;
    while (path[n] && path[n] != '.') n++;
    if (!path[n]) { tk_setValueForKey(obj, value, path); return; }
    char *first = tk_strndup(path, n);
    id target = tk_valueForKey(obj, first);
    free(first);
    if (target) tk_setValueForKeyPath(target, value, path + n + 1);
}
