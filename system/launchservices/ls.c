#include "ls.h"
#include <string.h>

static const Type builtins[] = {
    {"public.item", NULL, NULL}, {"public.data", "public.item", NULL},
    {"public.text", "public.data", NULL}, {"public.plain-text", "public.text", "txt"},
    {"public.html", "public.text", "html"}, {"public.json", "public.text", "json"},
    {"public.image", "public.data", NULL}, {"public.png", "public.image", "png"},
    {"public.jpeg", "public.image", "jpg"}, {"com.adobe.pdf", "public.data", "pdf"}
};

static int present(const char *s) { return s && *s; }
static int alpha(char c) { return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z'); }
static char fold(char c) { return c >= 'A' && c <= 'Z' ? c + ('a'-'A') : c; }

static int same_n(const char *s, const char *prefix, size_t n) {
    if (!s || !prefix || strlen(s) != n) return 0;
    for (size_t i = 0; i < n; ++i)
        if (fold(s[i]) != fold(prefix[i])) return 0;
    return 1;
}

static int same(const char *a, const char *b) {
    return b && same_n(a, b, strlen(b));
}

static int scheme(const char *s, size_t n) {
    if (!n || !alpha(*s)) return 0;
    for (size_t i = 1; i < n; ++i) {
        char c = s[i];
        if (!alpha(c) && !(c >= '0' && c <= '9') && !strchr("+.-", c)) return 0;
    }
    return 1;
}

void ls_init(Registry *r) {
    *r = (Registry){0};
    for (size_t i = 0; i < sizeof builtins / sizeof *builtins; ++i)
        r->types[r->ntypes++] = &builtins[i];
}

static const Type *lookup(const Registry *r, const char *id) {
    for (size_t i = 0; i < r->ntypes; ++i)
        if (same(r->types[i]->id, id)) return r->types[i];
    return NULL;
}

const char *ut_for_extension(const Registry *r, const char *ext) {
    if (same(ext, "jpeg")) ext = "jpg";
    if (same(ext, "htm")) ext = "html";
    for (size_t i = 0; i < r->ntypes; ++i)
        if (same(r->types[i]->extension, ext)) return r->types[i]->id;
    return NULL;
}

static int distance(const Registry *r, const char *id, const char *base) {
    for (int depth = 0; id && depth <= LS_TYPES; ++depth) {
        if (same(id, base)) return depth;
        const Type *t = lookup(r, id);
        id = t ? t->parent : NULL;
    }
    return -1;
}

int ut_conforms(const Registry *r, const char *id, const char *base) {
    return distance(r, id, base) >= 0;
}

static int rank_value(const char *rank) {
    if (same(rank, "Owner")) return 3;
    if (!rank || same(rank, "Default")) return 2;
    if (same(rank, "Alternate")) return 1;
    return 0;
}

Status ls_register(Registry *r, const Bundle *b) {
    if (!b || !present(b->id) || !present(b->name) || !present(b->path) ||
        !present(b->executable) || strchr(b->executable, '/') ||
        !strcmp(b->executable, ".") || !strcmp(b->executable, "..") ||
        (b->ndocs && !b->docs) || (b->nschemes && !b->schemes) ||
        (b->nexports && !b->exports)) return INVALID;
    if (r->count >= LS_MAX || b->ndocs > LS_MAX || b->nschemes > LS_MAX ||
        b->nexports > LS_TYPES - r->ntypes) return FULL;
    for (size_t i = 0; i < r->count; ++i)
        if (same(r->apps[i]->id, b->id) || same(r->apps[i]->path, b->path))
            return CONFLICT;
    for (size_t i = 0; i < b->nschemes; ++i)
        if (!present(b->schemes[i]) || !scheme(b->schemes[i], strlen(b->schemes[i])))
            return INVALID;
    for (size_t i = 0; i < b->ndocs; ++i) {
        const Document *d = &b->docs[i];
        if (!present(d->role) || (!present(d->uti) && !present(d->extension)))
            return INVALID;
    }
    /* Stage the entire graph before publishing any bindings. */
    Registry next = *r;
    for (size_t i = 0; i < b->nexports; ++i) {
        const Type *t = &b->exports[i];
        if (!present(t->id) || !present(t->extension)) return INVALID;
        if (lookup(&next, t->id) || ut_for_extension(&next, t->extension))
            return CONFLICT;
        next.types[next.ntypes++] = t;
    }
    for (size_t i = 0; i < b->nexports; ++i) {
        const Type *t = &b->exports[i];
        if (t->parent && (!lookup(&next, t->parent) ||
                          ut_conforms(&next, t->parent, t->id))) return INVALID;
    }
    next.apps[next.count++] = b;
    *r = next;
    return OK;
}

const Bundle *workspace_application(const Registry *r, const char *name) {
    if (!present(name)) return NULL;
    size_t len = strlen(name);
    if (len > 4 && same(name + len - 4, ".app")) len -= 4;
    for (size_t i = 0; i < r->count; ++i) {
        const Bundle *b = r->apps[i];
        if (same(b->path, name) || same_n(b->name, name, len)) return b;
    }
    return NULL;
}

const Bundle *workspace_handler(const Registry *r, const Target *target) {
    if (!target) return NULL;
    if (!target->file) {
        const char *url = target->original;
        const char *colon = url ? strchr(url, ':') : NULL;
        if (!colon || !scheme(url, colon-url) || same_n("file", url, colon-url))
            return NULL;
        for (size_t i = 0; i < r->count; ++i) {
            const Bundle *b = r->apps[i];
            for (size_t j = 0; j < b->nschemes; ++j)
                if (same_n(b->schemes[j], url, colon-url)) return b;
        }
        return NULL;
    }
    const char *slash = strrchr(target->file, '/');
    const char *leaf = slash ? slash+1 : target->file;
    const char *dot = strrchr(leaf, '.');
    if (!dot || dot == leaf || !dot[1]) return NULL;
    const char *type = ut_for_extension(r, dot+1);
    const Bundle *best = NULL;
    int best_depth = LS_TYPES+1, best_rank = 0;
    for (size_t i = 0; i < r->count; ++i) {
        const Bundle *b = r->apps[i];
        for (size_t j = 0; j < b->ndocs; ++j) {
            const Document *d = &b->docs[j];
            if (!same(d->role, "Editor") && !same(d->role, "Viewer")) continue;
            int rank = rank_value(d->rank);
            int depth = d->uti ? distance(r, type, d->uti) :
                        (same(dot+1, d->extension) ? 0 : -1);
            if (rank && depth >= 0 && (depth < best_depth ||
                (depth == best_depth && rank > best_rank))) {
                best = b;
                best_depth = depth;
                best_rank = rank;
            }
        }
    }
    return best;
}
