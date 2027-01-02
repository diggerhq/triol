/* N07 cookie storage: the RFC 6265 storage model behind NSHTTPCookieStorage.
 * Original Tirol code (Apache-2.0), written from RFC 6265 sections 5.1-5.4.
 * Not implemented: public-suffix checks, SameSite, the main-document-domain
 * accept policy (treated as always) and persistence. */
#include "internal.h"

#include <curl/curl.h>

#include <ctype.h>
#include <stdlib.h>
#include <string.h>

#define TN_MAX_COOKIES 3000

typedef struct {
    char *name, *value, *domain, *path;
    int64_t expires; /* 0: session cookie */
    int secure, http_only, host_only;
    uint64_t created; /* insertion sequence, kept on replace */
} cookie;

struct tn_cookie_store {
    cookie *items;
    size_t n, cap;
    uint64_t seq;
    tn_cookie_policy policy;
};

tn_cookie_store *tn_cookie_store_create(void)
{
    return calloc(1, sizeof(tn_cookie_store));
}

static void cookie_free(cookie *c)
{
    free(c->name);
    free(c->value);
    free(c->domain);
    free(c->path);
}

void tn_cookie_store_clear(tn_cookie_store *s)
{
    for (size_t i = 0; i < s->n; i++)
        cookie_free(&s->items[i]);
    s->n = 0;
}

void tn_cookie_store_free(tn_cookie_store *s)
{
    if (!s)
        return;
    tn_cookie_store_clear(s);
    free(s->items);
    free(s);
}

void tn_cookie_store_set_policy(tn_cookie_store *s, tn_cookie_policy p)
{
    s->policy = p;
}

static char *trim_dup(const char *a, const char *b)
{
    while (a < b && (*a == ' ' || *a == '\t'))
        a++;
    while (b > a && (b[-1] == ' ' || b[-1] == '\t'))
        b--;
    return tn_strndup(a, (size_t)(b - a));
}

/* RFC 6265 5.1.3 */
static int domain_match(const char *host, const char *domain)
{
    if (tn_strcaseeq(host, domain))
        return 1;
    size_t h = strlen(host), d = strlen(domain);
    return h > d && host[h - d - 1] == '.' &&
           tn_strcaseeq(host + h - d, domain) && !tn_host_is_ip(host);
}

/* RFC 6265 5.1.4 */
static int path_match(const char *req, const char *cpath)
{
    size_t n = strlen(cpath);
    if (strcmp(req, cpath) == 0)
        return 1;
    if (strncmp(req, cpath, n) != 0)
        return 0;
    return cpath[n - 1] == '/' || req[n] == '/';
}

static char *default_path(const char *path)
{
    const char *slash = strrchr(path, '/');
    if (!path[0] || path[0] != '/' || slash == path)
        return tn_strdup("/");
    return tn_strndup(path, (size_t)(slash - path));
}

int tn_cookie_store_set_from_header(tn_cookie_store *s, const char *url,
                                    const char *header, int64_t now)
{
    if (s->policy == TN_COOKIE_ACCEPT_NEVER)
        return 0;
    tn_url u;
    if (tn_url_parse(url, &u))
        return 0;
    int https = tn_strcaseeq(u.scheme, "https");
    int ok = 0;
    cookie c = {0};
    int have_max_age = 0, have_expires = 0;
    int64_t max_age = 0, expires = 0;

    const char *end = header + strcspn(header, ";");
    const char *eq = memchr(header, '=', (size_t)(end - header));
    if (!eq)
        goto out;
    c.name = trim_dup(header, eq);
    c.value = trim_dup(eq + 1, end);
    if (!c.name || !c.value || !c.name[0])
        goto out;
    if (strlen(c.name) + strlen(c.value) > 4096)
        goto out;

    for (const char *p = end; *p == ';';) {
        p++;
        const char *aend = p + strcspn(p, ";");
        const char *aeq = memchr(p, '=', (size_t)(aend - p));
        char *key = trim_dup(p, aeq ? aeq : aend);
        char *val = aeq ? trim_dup(aeq + 1, aend) : tn_strdup("");
        if (!key || !val) {
            free(key);
            free(val);
            goto out;
        }
        if (tn_strcaseeq(key, "Expires")) {
            time_t t = curl_getdate(val, NULL);
            if (t != -1) {
                have_expires = 1;
                expires = (int64_t)t;
            }
        } else if (tn_strcaseeq(key, "Max-Age")) {
            char *e;
            long long v = strtoll(val, &e, 10);
            if (*val && !*e && (isdigit((unsigned char)val[0]) || val[0] == '-')) {
                have_max_age = 1;
                max_age = v;
            }
        } else if (tn_strcaseeq(key, "Domain")) {
            if (val[0]) {
                free(c.domain);
                c.domain = tn_strdup(val[0] == '.' ? val + 1 : val);
                tn_lower(c.domain);
            }
        } else if (tn_strcaseeq(key, "Path")) {
            if (val[0] == '/') {
                free(c.path);
                c.path = tn_strdup(val);
            }
        } else if (tn_strcaseeq(key, "Secure")) {
            c.secure = 1;
        } else if (tn_strcaseeq(key, "HttpOnly")) {
            c.http_only = 1;
        }
        free(key);
        free(val);
        p = aend;
    }

    if (c.domain && c.domain[0]) {
        if (!domain_match(u.host, c.domain) ||
            (!strchr(c.domain, '.') && !tn_strcaseeq(c.domain, u.host)))
            goto out; /* foreign domain, or a bare TLD-like label */
    } else {
        free(c.domain);
        c.domain = tn_strdup(u.host);
        c.host_only = 1;
    }
    if (!c.path)
        c.path = default_path(u.path);
    if (!c.domain || !c.path)
        goto out;
    if (c.secure && !https)
        goto out;

    int expired = 0;
    if (have_max_age) {
        if (max_age <= 0)
            expired = 1;
        else
            c.expires = now + max_age;
    } else if (have_expires) {
        if (expires <= now)
            expired = 1;
        else
            c.expires = expires;
    }

    /* Replace the cookie with the same name, domain and path. */
    for (size_t i = 0; i < s->n; i++) {
        cookie *o = &s->items[i];
        if (strcmp(o->name, c.name) || strcmp(o->domain, c.domain) ||
            strcmp(o->path, c.path))
            continue;
        uint64_t created = o->created;
        cookie_free(o);
        s->items[i] = s->items[--s->n];
        if (expired) {
            ok = 1;
            goto out;
        }
        c.created = created;
        goto insert;
    }
    if (expired)
        goto out;
    c.created = ++s->seq;
insert:
    if (s->n >= TN_MAX_COOKIES)
        goto out;
    if (s->n == s->cap) {
        size_t cap = s->cap ? s->cap * 2 : 16;
        cookie *items = realloc(s->items, cap * sizeof *items);
        if (!items)
            goto out;
        s->items = items;
        s->cap = cap;
    }
    s->items[s->n++] = c;
    memset(&c, 0, sizeof c);
    ok = 1;
out:
    cookie_free(&c);
    tn_url_free(&u);
    return ok;
}

static int live(const cookie *c, int64_t now)
{
    return c->expires == 0 || c->expires > now;
}

static const cookie **matching(tn_cookie_store *s, const tn_url *u,
                               int64_t now, size_t *count)
{
    const cookie **out = calloc(s->n + 1, sizeof *out);
    size_t n = 0;
    if (!out)
        return NULL;
    int https = tn_strcaseeq(u->scheme, "https");
    for (size_t i = 0; i < s->n; i++) {
        const cookie *c = &s->items[i];
        if (!live(c, now) || (c->secure && !https))
            continue;
        if (c->host_only ? !tn_strcaseeq(u->host, c->domain)
                         : !domain_match(u->host, c->domain))
            continue;
        if (!path_match(u->path, c->path))
            continue;
        out[n++] = c;
    }
    /* RFC 6265 5.4 step 2: longer paths first, then earlier creation. */
    for (size_t i = 1; i < n; i++)
        for (size_t j = i; j > 0; j--) {
            const cookie *a = out[j - 1], *b = out[j];
            size_t la = strlen(a->path), lb = strlen(b->path);
            if (la > lb || (la == lb && a->created < b->created))
                break;
            out[j - 1] = b;
            out[j] = a;
        }
    *count = n;
    return out;
}

char *tn_cookie_store_header_for_url(tn_cookie_store *s, const char *url,
                                     int64_t now)
{
    tn_url u;
    if (tn_url_parse(url, &u))
        return tn_strdup("");
    size_t n = 0, len = 1;
    const cookie **m = matching(s, &u, now, &n);
    tn_url_free(&u);
    if (!m)
        return NULL;
    for (size_t i = 0; i < n; i++)
        len += strlen(m[i]->name) + strlen(m[i]->value) + 3;
    char *out = malloc(len);
    if (out) {
        out[0] = 0;
        for (size_t i = 0; i < n; i++) {
            if (i)
                strcat(out, "; ");
            strcat(out, m[i]->name);
            strcat(out, "=");
            strcat(out, m[i]->value);
        }
    }
    free(m);
    return out;
}

size_t tn_cookie_store_count(tn_cookie_store *s, int64_t now)
{
    size_t n = 0;
    for (size_t i = 0; i < s->n; i++)
        n += (size_t)live(&s->items[i], now);
    return n;
}

static int cmp_cookie(const void *pa, const void *pb)
{
    const cookie *a = *(const cookie *const *)pa, *b = *(const cookie *const *)pb;
    int r = strcmp(a->domain, b->domain);
    if (!r)
        r = strcmp(a->path, b->path);
    if (!r)
        r = strcmp(a->name, b->name);
    return r;
}

void tn_cookie_store_each(tn_cookie_store *s, int64_t now,
                          void (*fn)(void *ctx, const tn_cookie_info *c),
                          void *ctx)
{
    const cookie **all = calloc(s->n + 1, sizeof *all);
    size_t n = 0;
    if (!all)
        return;
    for (size_t i = 0; i < s->n; i++)
        if (live(&s->items[i], now))
            all[n++] = &s->items[i];
    qsort(all, n, sizeof *all, cmp_cookie);
    for (size_t i = 0; i < n; i++) {
        tn_cookie_info info = {all[i]->name, all[i]->value, all[i]->domain,
                               all[i]->path, all[i]->expires, all[i]->secure,
                               all[i]->http_only, all[i]->host_only};
        fn(ctx, &info);
    }
    free(all);
}
