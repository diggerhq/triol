/* N07 memory URL cache with HTTP freshness and validators (RFC 9111 subset).
 * Original Tirol code (Apache-2.0). Stores 200 responses to GET only, keyed
 * by URL; ignores Vary except "*"; LRU eviction by memory capacity; an entry
 * may use at most 5% of the capacity, following NSURLCache's documented rule.
 * No disk store. */
#include "internal.h"

#include <curl/curl.h>

#include <ctype.h>
#include <stdlib.h>
#include <string.h>

struct tn_cache_entry {
    char *url;
    tn_response *resp;
    uint8_t *body;
    size_t len;
    int64_t stored;
    int64_t lifetime; /* seconds fresh after stored */
    int no_cache;     /* must revalidate before every use */
    uint64_t used;
};

struct tn_url_cache {
    tn_cache_entry **e;
    size_t n, cap;
    size_t capacity, usage;
    uint64_t clock;
};

tn_url_cache *tn_url_cache_create(size_t capacity)
{
    tn_url_cache *c = calloc(1, sizeof *c);
    if (c)
        c->capacity = capacity;
    return c;
}

static size_t entry_size(const tn_cache_entry *e)
{
    size_t n = e->len + strlen(e->url) + 64;
    for (size_t i = 0; i < e->resp->headers.n; i++)
        n += strlen(e->resp->headers.name[i]) + strlen(e->resp->headers.value[i]);
    return n;
}

static void entry_free(tn_cache_entry *e)
{
    free(e->url);
    tn_response_free(e->resp);
    free(e->body);
    free(e);
}

static void remove_at(tn_url_cache *c, size_t i)
{
    c->usage -= entry_size(c->e[i]);
    entry_free(c->e[i]);
    c->e[i] = c->e[--c->n];
}

void tn_url_cache_clear(tn_url_cache *c)
{
    while (c->n)
        remove_at(c, c->n - 1);
}

void tn_url_cache_free(tn_url_cache *c)
{
    if (!c)
        return;
    tn_url_cache_clear(c);
    free(c->e);
    free(c);
}

size_t tn_url_cache_usage(const tn_url_cache *c) { return c->usage; }
size_t tn_url_cache_count(const tn_url_cache *c) { return c->n; }
size_t tn_url_cache_entry_limit(const tn_url_cache *c) { return c->capacity / 20; }

void tn_cache_control_parse(const tn_headers *h, tn_cache_control *cc)
{
    memset(cc, 0, sizeof *cc);
    cc->max_age = -1;
    for (size_t i = 0; i < h->n; i++) {
        int pragma = tn_strcaseeq(h->name[i], "Pragma");
        if (!pragma && !tn_strcaseeq(h->name[i], "Cache-Control"))
            continue;
        const char *p = h->value[i];
        while (*p) {
            while (*p == ' ' || *p == ',' || *p == '\t')
                p++;
            size_t n = strcspn(p, ",");
            size_t k = strcspn(p, "=,");
            if (pragma) {
                if (k == 8 && tn_strncaseeq(p, "no-cache", 8))
                    cc->no_cache = 1;
            } else if (k == 8 && tn_strncaseeq(p, "no-store", 8)) {
                cc->no_store = 1;
            } else if (k == 8 && tn_strncaseeq(p, "no-cache", 8)) {
                cc->no_cache = 1;
            } else if (k == 15 && tn_strncaseeq(p, "must-revalidate", 15)) {
                cc->must_revalidate = 1;
            } else if (k == 7 && tn_strncaseeq(p, "max-age", 7) && p[7] == '=') {
                const char *v = p + 8;
                if (*v == '"')
                    v++;
                if (isdigit((unsigned char)*v))
                    cc->max_age = strtoll(v, NULL, 10);
                else
                    cc->max_age = 0; /* invalid: treat as stale */
            }
            p += n;
        }
    }
}

static int64_t http_date(const char *v)
{
    if (!v)
        return -1;
    time_t t = curl_getdate(v, NULL);
    return t == -1 ? -1 : (int64_t)t;
}

int tn_url_cache_storable(const tn_request *req, const tn_response *resp)
{
    if (strcmp(req->method, "GET") || resp->status != 200)
        return 0;
    tn_cache_control a, b;
    tn_cache_control_parse(&req->headers, &a);
    tn_cache_control_parse(&resp->headers, &b);
    if (a.no_store || b.no_store)
        return 0;
    const char *vary = tn_headers_get(&resp->headers, "Vary");
    if (vary && strchr(vary, '*'))
        return 0;
    return 1;
}

/* RFC 9111 4.2.1 and 4.2.2 (10% heuristic from Last-Modified). */
static int64_t lifetime_of(const tn_response *r, int64_t now)
{
    tn_cache_control cc;
    tn_cache_control_parse(&r->headers, &cc);
    if (cc.max_age >= 0)
        return cc.max_age;
    int64_t date = http_date(tn_headers_get(&r->headers, "Date"));
    if (date < 0)
        date = now;
    const char *ex = tn_headers_get(&r->headers, "Expires");
    if (ex) {
        int64_t e = http_date(ex);
        return e > date ? e - date : 0;
    }
    int64_t lm = http_date(tn_headers_get(&r->headers, "Last-Modified"));
    if (lm >= 0 && lm < date)
        return (date - lm) / 10;
    return 0;
}

static int find(const tn_url_cache *c, const char *url)
{
    for (size_t i = 0; i < c->n; i++)
        if (strcmp(c->e[i]->url, url) == 0)
            return (int)i;
    return -1;
}

const tn_cache_entry *tn_url_cache_lookup(tn_url_cache *c, const char *url)
{
    int i = find(c, url);
    if (i < 0)
        return NULL;
    c->e[i]->used = ++c->clock;
    return c->e[i];
}

int tn_url_cache_is_fresh(const tn_cache_entry *e, int64_t now)
{
    return !e->no_cache && now >= e->stored && now - e->stored < e->lifetime;
}

const char *tn_cache_entry_etag(const tn_cache_entry *e)
{
    return tn_headers_get(&e->resp->headers, "ETag");
}

const char *tn_cache_entry_last_modified(const tn_cache_entry *e)
{
    return tn_headers_get(&e->resp->headers, "Last-Modified");
}

tn_response *tn_cache_entry_response(const tn_cache_entry *e)
{
    tn_response *r = tn_response_clone(e->resp);
    if (r)
        r->from_cache = 1;
    return r;
}

const uint8_t *tn_cache_entry_body(const tn_cache_entry *e, size_t *len)
{
    *len = e->len;
    return e->body;
}

static void set_policy(tn_cache_entry *e, const tn_response *r, int64_t now)
{
    tn_cache_control cc;
    tn_cache_control_parse(&r->headers, &cc);
    e->stored = now;
    e->lifetime = lifetime_of(r, now);
    e->no_cache = cc.no_cache;
}

int tn_url_cache_store(tn_url_cache *c, const tn_request *req,
                       const tn_response *resp, const uint8_t *body,
                       size_t len, int64_t now)
{
    if (!tn_url_cache_storable(req, resp))
        return 0;
    tn_cache_entry *e = calloc(1, sizeof *e);
    if (!e)
        return 0;
    e->url = tn_strdup(req->url);
    e->resp = tn_response_clone(resp);
    e->body = malloc(len ? len : 1);
    if (!e->url || !e->resp || !e->body) {
        entry_free(e);
        return 0;
    }
    if (len)
        memcpy(e->body, body, len);
    e->len = len;
    e->resp->from_cache = 0;
    set_policy(e, resp, now);
    size_t size = entry_size(e);
    if (size > c->capacity / 20) {
        entry_free(e);
        return 0;
    }
    int old = find(c, e->url);
    if (old >= 0)
        remove_at(c, (size_t)old);
    while (c->n && c->usage + size > c->capacity) {
        size_t lru = 0;
        for (size_t i = 1; i < c->n; i++)
            if (c->e[i]->used < c->e[lru]->used)
                lru = i;
        remove_at(c, lru);
    }
    if (c->n == c->cap) {
        size_t cap = c->cap ? c->cap * 2 : 16;
        tn_cache_entry **v = realloc(c->e, cap * sizeof *v);
        if (!v) {
            entry_free(e);
            return 0;
        }
        c->e = v;
        c->cap = cap;
    }
    e->used = ++c->clock;
    c->e[c->n++] = e;
    c->usage += size;
    return 1;
}

void tn_url_cache_revalidated(tn_url_cache *c, const char *url,
                              const tn_headers *fresh, int64_t now)
{
    int i = find(c, url);
    if (i < 0)
        return;
    tn_cache_entry *e = c->e[i];
    c->usage -= entry_size(e);
    /* RFC 9111 4.3.4: update stored header fields from the 304. */
    static const char *keep[] = {"Cache-Control", "Expires", "Date", "ETag",
                                 "Last-Modified", "Pragma"};
    for (size_t k = 0; k < sizeof keep / sizeof *keep; k++) {
        const char *v = tn_headers_get(fresh, keep[k]);
        if (v)
            tn_headers_set(&e->resp->headers, keep[k], v);
    }
    set_policy(e, e->resp, now);
    c->usage += entry_size(e);
}
