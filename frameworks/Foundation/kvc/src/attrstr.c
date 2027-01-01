/* NSAttributedString and NSMutableAttributedString. Tirol-original, Apache-2.0.
 *
 * Text is stored as UTF-16 code units (Foundation's length unit). Attributes are
 * kept as maximal runs: after every mutation adjacent runs with equal attribute
 * dictionaries (-isEqual: on every value) are merged, so -attributesAtIndex:
 * effectiveRange: returns the longest range. */
#include "internal.h"

struct tk_attrs { tk_size n; char **names; id *values; };
typedef struct run { tk_size len; tk_attrs *attrs; } run;
struct tk_astr {
    unsigned short *u; tk_size n;   /* UTF-16 */
    run *runs; tk_size nruns;
};

static tk_attrs *attrs_new(tk_size n) {
    tk_attrs *a = tk_xalloc(sizeof *a);
    a->names = tk_xalloc((n ? n : 1) * sizeof(char *));
    a->values = tk_xalloc((n ? n : 1) * sizeof(id));
    return a;
}
static void attrs_free(tk_attrs *a) {
    if (!a) return;
    for (tk_size i = 0; i < a->n; i++) free(a->names[i]);
    free(a->names); free(a->values); free(a);
}
/* insert or replace, keeping names sorted; value nil removes */
static tk_attrs *attrs_with(const tk_attrs *a, const char *name, id value) {
    tk_attrs *r = attrs_new((a ? a->n : 0) + 1);
    int placed = 0;
    for (tk_size i = 0; a && i <= a->n; i++) {
        int c = i < a->n ? strcmp(a->names[i], name) : 1;
        if (!placed && c >= 0) {
            placed = 1;
            if (value) { r->names[r->n] = tk_strdup(name); r->values[r->n++] = value; }
            if (c == 0) continue;
        }
        if (i < a->n) { r->names[r->n] = tk_strdup(a->names[i]); r->values[r->n++] = a->values[i]; }
    }
    if (!a && value) { r->names[0] = tk_strdup(name); r->values[0] = value; r->n = 1; }
    return r;
}
static tk_attrs *attrs_copy(const tk_attrs *a) {
    tk_attrs *r = attrs_new(a ? a->n : 0);
    for (tk_size i = 0; a && i < a->n; i++) { r->names[i] = tk_strdup(a->names[i]); r->values[i] = a->values[i]; }
    r->n = a ? a->n : 0;
    return r;
}
__attribute__((unused)) static int attrs_equal(const tk_attrs *a, const tk_attrs *b) {
    if (a->n != b->n) return 0;
    for (tk_size i = 0; i < a->n; i++)
        if (!tk_streq(a->names[i], b->names[i]) || !tk_is_equal(a->values[i], b->values[i])) return 0;
    return 1;
}

tk_attrs *tk_attrs_make(tk_size n, const char *const *names, const id *values) {
    tk_attrs *a = attrs_new(0);
    for (tk_size i = 0; i < n; i++) {
        tk_attrs *b = attrs_with(a, names[i], values[i]);
        attrs_free(a);
        a = b;
    }
    return a;
}
tk_size tk_attrs_count(const tk_attrs *a) { return a ? a->n : 0; }
const char *tk_attrs_name(const tk_attrs *a, tk_size i) { return a->names[i]; }
id tk_attrs_get(const tk_attrs *a, const char *name) {
    for (tk_size i = 0; a && i < a->n; i++)
        if (tk_streq(a->names[i], name)) return a->values[i];
    return nil;
}

/* ---- UTF-8 <-> UTF-16 */
static unsigned short *to_utf16(const char *s, tk_size *out_n) {
    tk_size cap = tk_strlen(s) + 1, n = 0;
    unsigned short *u = tk_xalloc(cap * sizeof *u);
    const unsigned char *p = (const unsigned char *)s;
    while (*p) {
        unsigned c = *p++;
        if (c >= 0xc0) {
            int more = c >= 0xf0 ? 3 : c >= 0xe0 ? 2 : 1;
            c &= 0x3f >> more;
            while (more-- && (*p & 0xc0) == 0x80) c = (c << 6) | (*p++ & 0x3f);
        }
        if (c >= 0x10000) { c -= 0x10000; u[n++] = (unsigned short)(0xd800 + (c >> 10)); u[n++] = (unsigned short)(0xdc00 + (c & 0x3ff)); }
        else u[n++] = (unsigned short)c;
    }
    *out_n = n;
    return u;
}
static char *to_utf8(const unsigned short *u, tk_size n) {
    tk_buf b = {0};
    for (tk_size i = 0; i < n; i++) {
        unsigned c = u[i];
        if (c >= 0xd800 && c < 0xdc00 && i + 1 < n) c = 0x10000 + ((c - 0xd800) << 10) + (u[++i] - 0xdc00);
        char t[4];
        int k = 0;
        if (c < 0x80) t[k++] = (char)c;
        else if (c < 0x800) { t[k++] = (char)(0xc0 | c >> 6); t[k++] = (char)(0x80 | (c & 0x3f)); }
        else if (c < 0x10000) { t[k++] = (char)(0xe0 | c >> 12); t[k++] = (char)(0x80 | ((c >> 6) & 0x3f)); t[k++] = (char)(0x80 | (c & 0x3f)); }
        else { t[k++] = (char)(0xf0 | c >> 18); t[k++] = (char)(0x80 | ((c >> 12) & 0x3f)); t[k++] = (char)(0x80 | ((c >> 6) & 0x3f)); t[k++] = (char)(0x80 | (c & 0x3f)); }
        tk_buf_putn(&b, t, (tk_size)k);
    }
    return tk_buf_take(&b);
}

/* ---- runs */
static void insert_run(tk_astr *s, tk_size at, tk_size len, tk_attrs *a) {
    run *r = tk_xalloc((s->nruns + 1) * sizeof *r);
    for (tk_size i = 0; i < at; i++) r[i] = s->runs[i];
    r[at].len = len; r[at].attrs = a;
    for (tk_size i = at; i < s->nruns; i++) r[i + 1] = s->runs[i];
    free(s->runs);
    s->runs = r;
    s->nruns++;
}
static void delete_run(tk_astr *s, tk_size at) {
    attrs_free(s->runs[at].attrs);
    for (tk_size i = at; i + 1 < s->nruns; i++) s->runs[i] = s->runs[i + 1];
    s->nruns--;
}
/* make a run boundary at index i; returns the index of the run starting there */
static tk_size split(tk_astr *s, tk_size i) {
    tk_size pos = 0;
    for (tk_size k = 0; k < s->nruns; k++) {
        if (pos == i) return k;
        if (i < pos + s->runs[k].len) {
            tk_size left = i - pos;
            insert_run(s, k + 1, s->runs[k].len - left, attrs_copy(s->runs[k].attrs));
            s->runs[k].len = left;
            return k + 1;
        }
        pos += s->runs[k].len;
    }
    return s->nruns;
}
static void coalesce(tk_astr *s) {
    for (tk_size k = 0; k < s->nruns;) {
        if (!s->runs[k].len) { delete_run(s, k); continue; }
        k++;
    }
#ifndef TK_MUTANT_NO_COALESCE
    for (tk_size k = 0; k + 1 < s->nruns;) {
        if (attrs_equal(s->runs[k].attrs, s->runs[k + 1].attrs)) {
            s->runs[k].len += s->runs[k + 1].len;
            delete_run(s, k + 1);
            continue;
        }
        k++;
    }
#endif
}

static int check_range(const tk_astr *s, tk_range r) {
    if (r.location > s->n || r.length > s->n - r.location) {
        tk_raise("NSRangeException", "Out of bounds");
        return 0;
    }
    return 1;
}

tk_astr *tk_astr_make(const char *utf8, const tk_attrs *attrs) {
    tk_astr *s = tk_xalloc(sizeof *s);
    s->u = to_utf16(utf8, &s->n);
    if (s->n) insert_run(s, 0, s->n, attrs_copy(attrs));
    return s;
}
void tk_astr_free(tk_astr *s) {
    if (!s) return;
    while (s->nruns) delete_run(s, s->nruns - 1);
    free(s->runs); free(s->u); free(s);
}
tk_size tk_astr_length(const tk_astr *s) { return s->n; }
char *tk_astr_string(const tk_astr *s) { return to_utf8(s->u, s->n); }
tk_size tk_astr_run_count(const tk_astr *s) { return s->nruns; }

const tk_attrs *tk_astr_attributes_at(const tk_astr *s, tk_size i, tk_range *eff) {
    if (i >= s->n) { tk_raise("NSRangeException", "Out of bounds"); return 0; }
    tk_size pos = 0;
    for (tk_size k = 0; k < s->nruns; k++) {
        if (i < pos + s->runs[k].len) {
            if (eff) { eff->location = pos; eff->length = s->runs[k].len; }
            return s->runs[k].attrs;
        }
        pos += s->runs[k].len;
    }
    return 0;
}

id tk_astr_attribute_at(const tk_astr *s, const char *name, tk_size i, tk_range *eff) {
    const tk_attrs *a = tk_astr_attributes_at(s, i, eff);
    return a ? tk_attrs_get(a, name) : nil;
}

static int same(id a, id b) { return a ? tk_is_equal(a, b) : !b; }

id tk_astr_attribute_longest(const tk_astr *s, const char *name, tk_size i, tk_range *lg, tk_range in) {
    if (!check_range(s, in) || i < in.location || i >= in.location + in.length) {
        if (in.length) tk_raise("NSRangeException", "Out of bounds");
        return nil;
    }
    tk_range eff;
    id v = tk_astr_attribute_at(s, name, i, &eff);
    tk_size lo = eff.location, hi = eff.location + eff.length;
    while (lo > in.location) {
        tk_range e2;
        id w = tk_astr_attribute_at(s, name, lo - 1, &e2);
        if (!same(v, w)) break;
        lo = e2.location;
    }
    while (hi < in.location + in.length) {
        tk_range e2;
        id w = tk_astr_attribute_at(s, name, hi, &e2);
        if (!same(v, w)) break;
        hi = e2.location + e2.length;
    }
    if (lo < in.location) lo = in.location;
    if (hi > in.location + in.length) hi = in.location + in.length;
    if (lg) { lg->location = lo; lg->length = hi - lo; }
    return v;
}

typedef tk_attrs *(*edit_fn)(const tk_attrs *old, const char *name, id value, const tk_attrs *set);
static tk_attrs *edit_set(const tk_attrs *o, const char *n, id v, const tk_attrs *set) { (void)o; (void)n; (void)v; return attrs_copy(set); }
static tk_attrs *edit_add(const tk_attrs *o, const char *n, id v, const tk_attrs *set) { (void)set; return attrs_with(o, n, v); }

static int edit(tk_astr *s, tk_range r, edit_fn f, const char *name, id value, const tk_attrs *set) {
    if (!check_range(s, r)) return 0;
    if (!r.length) return 1;
    tk_size a = split(s, r.location);
    tk_size b = split(s, r.location + r.length);
    for (tk_size k = a; k < b; k++) {
        tk_attrs *n = f(s->runs[k].attrs, name, value, set);
        attrs_free(s->runs[k].attrs);
        s->runs[k].attrs = n;
    }
    coalesce(s);
    return 1;
}

int tk_astr_set_attributes(tk_astr *s, const tk_attrs *attrs, tk_range r) { return edit(s, r, edit_set, 0, nil, attrs); }
int tk_astr_add_attribute(tk_astr *s, const char *name, id value, tk_range r) {
    if (!value) { tk_raise("NSInvalidArgumentException", "nil value"); return 0; }
    return edit(s, r, edit_add, name, value, 0);
}
int tk_astr_remove_attribute(tk_astr *s, const char *name, tk_range r) { return edit(s, r, edit_add, name, nil, 0); }

int tk_astr_replace(tk_astr *s, tk_range r, const char *utf8) {
    if (!check_range(s, r)) return 0;
    tk_attrs *a;
    if (r.length) a = attrs_copy(tk_astr_attributes_at(s, r.location, 0));
    else if (r.location) a = attrs_copy(tk_astr_attributes_at(s, r.location - 1, 0));
    else if (s->n) a = attrs_copy(tk_astr_attributes_at(s, 0, 0));
    else a = attrs_new(0);
    tk_size nn;
    unsigned short *ins = to_utf16(utf8, &nn);
    tk_size first = split(s, r.location), last = split(s, r.location + r.length);
    for (tk_size k = first; k < last; k++) delete_run(s, first);
    insert_run(s, first, nn, a);
    unsigned short *u = tk_xalloc((s->n - r.length + nn + 1) * sizeof *u);
    memcpy(u, s->u, r.location * sizeof *u);
    memcpy(u + r.location, ins, nn * sizeof *u);
    memcpy(u + r.location + nn, s->u + r.location + r.length, (s->n - r.location - r.length) * sizeof *u);
    free(s->u);
    free(ins);
    s->u = u;
    s->n = s->n - r.length + nn;
    coalesce(s);
    return 1;
}

void tk_astr_enumerate_attribute(const tk_astr *s, const char *name, tk_range in, tk_astr_visit f, void *ctx) {
    if (!check_range(s, in)) return;
    tk_size i = in.location, end = in.location + in.length;
    int stop = 0;
    while (i < end && !stop) {
        tk_range lg;
        id v = tk_astr_attribute_longest(s, name, i, &lg, in);
        f(ctx, v, lg, &stop);
        i = lg.location + lg.length;
    }
}

void tk_attrs_release(tk_attrs *a) { attrs_free(a); }
