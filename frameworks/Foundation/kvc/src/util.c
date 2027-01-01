/* Small string and vector helpers. Tirol-original, Apache-2.0. */
#include "internal.h"

tk_size tk_strlen(const char *s) { tk_size n = 0; while (s[n]) n++; return n; }
int tk_streq(const char *a, const char *b) { return a && b && strcmp(a, b) == 0; }
int tk_strneq(const char *a, const char *b, tk_size n) {
    for (tk_size i = 0; i < n; i++) {
        if (a[i] != b[i]) return 0;
        if (!a[i]) return 1;
    }
    return 1;
}

void *tk_xalloc(tk_size n) {
    void *p = malloc(n ? n : 1);
    if (!p) {
        tk_raise("NSMallocException", "out of memory");
        return 0;
    }
    memset(p, 0, n ? n : 1);
    return p;
}

void *tk_grow(void *p, tk_size old_bytes, tk_size new_bytes) {
    void *q = tk_xalloc(new_bytes);
    if (q && p) memcpy(q, p, old_bytes < new_bytes ? old_bytes : new_bytes);
    free(p);
    return q;
}

char *tk_strndup(const char *s, tk_size n) {
    char *d = tk_xalloc(n + 1);
    if (d) memcpy(d, s, n);
    return d;
}
char *tk_strdup(const char *s) { return tk_strndup(s, tk_strlen(s)); }

char *tk_concat3(const char *a, const char *b, const char *c) {
    tk_buf buf = {0};
    tk_buf_puts(&buf, a);
    tk_buf_puts(&buf, b);
    tk_buf_puts(&buf, c);
    return tk_buf_take(&buf);
}

void tk_buf_putn(tk_buf *b, const char *s, tk_size n) {
    if (b->n + n + 1 > b->cap) {
        tk_size cap = b->cap ? b->cap : 32;
        while (cap < b->n + n + 1) cap *= 2;
        b->p = tk_grow(b->p, b->n, cap);
        b->cap = cap;
    }
    memcpy(b->p + b->n, s, n);
    b->n += n;
    b->p[b->n] = 0;
}
void tk_buf_puts(tk_buf *b, const char *s) { tk_buf_putn(b, s, tk_strlen(s)); }
void tk_buf_putc(tk_buf *b, char c) { tk_buf_putn(b, &c, 1); }
char *tk_buf_take(tk_buf *b) {
    if (!b->p) tk_buf_putn(b, "", 0);
    char *p = b->p;
    b->p = 0; b->n = b->cap = 0;
    return p;
}

void tk_vec_push(tk_vec *v, id x) {
    if (v->n == v->cap) {
        tk_size cap = v->cap ? v->cap * 2 : 8;
        v->p = tk_grow(v->p, v->n * sizeof(id), cap * sizeof(id));
        v->cap = cap;
    }
    v->p[v->n++] = x;
}
