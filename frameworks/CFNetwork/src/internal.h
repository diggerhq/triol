/* N07 internal helpers. Original Tirol code (Apache-2.0). */
#ifndef TN_INTERNAL_H
#define TN_INTERNAL_H

#include "tn_cfnetwork.h"

#include <stddef.h>
#include <stdint.h>

/* Bounded header list: names keep their case, lookups ignore it. */
#define TN_MAX_HEADERS 128
#define TN_MAX_FIELD 8192

typedef struct {
    size_t n;
    char *name[TN_MAX_HEADERS];
    char *value[TN_MAX_HEADERS];
} tn_headers;

void tn_headers_init(tn_headers *h);
void tn_headers_clear(tn_headers *h);
int tn_headers_copy(tn_headers *dst, const tn_headers *src);
/* Appends; returns -1 when the fixed maximum would be exceeded. */
int tn_headers_add(tn_headers *h, const char *name, const char *value);
/* Replaces every field with this name by one; NULL value removes. */
int tn_headers_set(tn_headers *h, const char *name, const char *value);
const char *tn_headers_get(const tn_headers *h, const char *name);

char *tn_strdup(const char *s);
char *tn_strndup(const char *s, size_t n);
int tn_strcaseeq(const char *a, const char *b);
int tn_strncaseeq(const char *a, const char *b, size_t n);
void tn_lower(char *s);

/* URL pieces via libcurl's CURLU parser. Caller frees with free(). */
typedef struct {
    char *scheme, *host, *path; /* path always begins with '/' */
    long port;
} tn_url;
int tn_url_parse(const char *url, tn_url *out);
void tn_url_free(tn_url *u);
/* Resolves `ref` against `base` (RFC 3986). Caller frees. NULL on error. */
char *tn_url_resolve(const char *base, const char *ref);
int tn_host_is_ip(const char *host);

struct tn_request {
    char *url;
    char *method;
    tn_headers headers;
    uint8_t *body;
    size_t body_len;
    tn_cache_policy cache_policy;
    int cache_policy_set;
    double timeout;
};

struct tn_response {
    char *url;
    int status;
    char protocol[16];
    tn_headers headers;
    char *mime;
    int from_cache;
};

tn_response *tn_response_new(const char *url, int status, const char *proto,
                             const tn_headers *h);
tn_response *tn_response_clone(const tn_response *r);
void tn_response_free(tn_response *r);

/* Cache-Control facts of one header list. */
typedef struct {
    int no_store, no_cache, must_revalidate;
    int64_t max_age; /* -1 when absent */
} tn_cache_control;
void tn_cache_control_parse(const tn_headers *h, tn_cache_control *cc);

/* Cache internals used by the session. */
typedef struct tn_cache_entry tn_cache_entry;
const tn_cache_entry *tn_url_cache_lookup(tn_url_cache *c, const char *url);
int tn_url_cache_is_fresh(const tn_cache_entry *e, int64_t now);
const char *tn_cache_entry_etag(const tn_cache_entry *e);
const char *tn_cache_entry_last_modified(const tn_cache_entry *e);
tn_response *tn_cache_entry_response(const tn_cache_entry *e);
const uint8_t *tn_cache_entry_body(const tn_cache_entry *e, size_t *len);
/* Stores a 200 GET response when the headers allow it; returns 1 stored. */
int tn_url_cache_store(tn_url_cache *c, const tn_request *req,
                       const tn_response *resp, const uint8_t *body,
                       size_t len, int64_t now);
/* After a 304: refresh the stored time and freshness from new headers. */
void tn_url_cache_revalidated(tn_url_cache *c, const char *url,
                              const tn_headers *fresh, int64_t now);
/* 1 when this request and response may enter the cache. */
int tn_url_cache_storable(const tn_request *req, const tn_response *resp);
/* Largest body one entry may hold (5% of capacity). */
size_t tn_url_cache_entry_limit(const tn_url_cache *c);

int tn_map_curl_error(int curl_code);

#endif
