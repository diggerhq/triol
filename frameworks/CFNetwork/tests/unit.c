/* N07 unit tests without network: cookies, cache freshness, URL resolution,
 * error mapping. Original Tirol test code (Apache-2.0). */
#include "internal.h"

#include <curl/curl.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures, checks;

#define CHECK(cond)                                                          \
    do {                                                                     \
        checks++;                                                            \
        if (!(cond)) {                                                       \
            failures++;                                                      \
            fprintf(stderr, "FAIL %s:%d %s\n", __FILE__, __LINE__, #cond);   \
        }                                                                    \
    } while (0)

static void expect_header(tn_cookie_store *s, const char *url, int64_t now,
                          const char *want)
{
    char *h = tn_cookie_store_header_for_url(s, url, now);
    checks++;
    if (!h || strcmp(h, want)) {
        failures++;
        fprintf(stderr, "FAIL cookie header for %s: got '%s' want '%s'\n", url,
                h ? h : "(null)", want);
    }
    free(h);
}

static void cookies(void)
{
    const int64_t now = 1800000000; /* 2027-01-15 */
    tn_cookie_store *s = tn_cookie_store_create();
    const char *u = "https://www.example.test/docs/a/page";

    CHECK(tn_cookie_store_set_from_header(s, u, "sid=1", now));
    CHECK(tn_cookie_store_set_from_header(s, u, "lang=en; Path=/", now));
    CHECK(tn_cookie_store_set_from_header(s, u, "wide=1; Domain=.example.test; Path=/", now));
    CHECK(!tn_cookie_store_set_from_header(s, u, "evil=1; Domain=other.test", now));
    CHECK(!tn_cookie_store_set_from_header(s, u, "tld=1; Domain=test", now));
    CHECK(!tn_cookie_store_set_from_header(s, u, "novalue", now));
    CHECK(!tn_cookie_store_set_from_header(s, u, "=anon", now));
    CHECK(!tn_cookie_store_set_from_header(s, "http://www.example.test/", "sec=1; Secure", now));
    CHECK(tn_cookie_store_set_from_header(s, u, "sec=1; Secure; Path=/", now));
    CHECK(tn_cookie_store_count(s, now) == 4);

    /* default-path of /docs/a/page is /docs/a; longer paths sort first */
    expect_header(s, u, now, "sid=1; lang=en; wide=1; sec=1");
    expect_header(s, "https://www.example.test/docs/ab", now, "lang=en; wide=1; sec=1");
    expect_header(s, "https://www.example.test/docs/a", now, "sid=1; lang=en; wide=1; sec=1");
    expect_header(s, "http://www.example.test/", now, "lang=en; wide=1");
    expect_header(s, "https://api.example.test/", now, "wide=1");
    expect_header(s, "https://example.test/", now, "wide=1");
    expect_header(s, "https://badexample.test/", now, "");

    /* replacement keeps order of creation; Max-Age=0 deletes */
    CHECK(tn_cookie_store_set_from_header(s, u, "lang=fr; Path=/", now));
    expect_header(s, "https://www.example.test/", now, "lang=fr; wide=1; sec=1");
    CHECK(tn_cookie_store_set_from_header(s, u, "lang=x; Path=/; Max-Age=0", now));
    expect_header(s, "https://www.example.test/", now, "wide=1; sec=1");

    /* expiry: Max-Age beats Expires; past Expires is not stored */
    CHECK(tn_cookie_store_set_from_header(s, u,
          "t=1; Path=/; Max-Age=60; Expires=Wed, 09 Jun 2021 10:18:14 GMT", now));
    expect_header(s, "https://www.example.test/", now + 59, "wide=1; sec=1; t=1");
    expect_header(s, "https://www.example.test/", now + 60, "wide=1; sec=1");
    CHECK(!tn_cookie_store_set_from_header(s, u,
          "old=1; Path=/; Expires=Wed, 09 Jun 2021 10:18:14 GMT", now));

    /* IP hosts never domain-match a suffix */
    CHECK(!tn_cookie_store_set_from_header(s, "http://10.0.0.1/", "ip=1; Domain=0.0.1", now));
    CHECK(tn_cookie_store_set_from_header(s, "http://10.0.0.1/", "ip=1", now));
    expect_header(s, "http://10.0.0.1/", now, "ip=1");

    tn_cookie_store_set_policy(s, TN_COOKIE_ACCEPT_NEVER);
    CHECK(!tn_cookie_store_set_from_header(s, u, "never=1", now));
    tn_cookie_store_free(s);
}

static tn_response *resp(int status, const char *cc, const char *extra_name,
                         const char *extra_value)
{
    tn_headers h;
    tn_headers_init(&h);
    if (cc)
        tn_headers_add(&h, "Cache-Control", cc);
    if (extra_name)
        tn_headers_add(&h, extra_name, extra_value);
    tn_headers_add(&h, "Content-Type", "Text/Plain; charset=utf-8");
    tn_response *r = tn_response_new("https://h.test/x", status, "HTTP/1.1", &h);
    tn_headers_clear(&h);
    return r;
}

static void cache(void)
{
    const int64_t now = 1800000000;
    tn_url_cache *c = tn_url_cache_create(100000);
    tn_request *get = tn_request_create("https://h.test/x");
    tn_request *post = tn_request_copy(get);
    tn_request_set_method(post, "POST");

    tn_response *r = resp(200, "max-age=60", NULL, NULL);
    CHECK(strcmp(tn_response_mime_type(r), "text/plain") == 0);
    CHECK(tn_url_cache_store(c, get, r, (const uint8_t *)"abc", 3, now));
    const tn_cache_entry *e = tn_url_cache_lookup(c, "https://h.test/x");
    CHECK(e && tn_url_cache_is_fresh(e, now + 59) && !tn_url_cache_is_fresh(e, now + 60));
    CHECK(!tn_url_cache_store(c, post, r, (const uint8_t *)"abc", 3, now));
    tn_response_free(r);

    r = resp(200, "no-store", NULL, NULL);
    CHECK(!tn_url_cache_storable(get, r));
    tn_response_free(r);
    r = resp(404, "max-age=60", NULL, NULL);
    CHECK(!tn_url_cache_storable(get, r));
    tn_response_free(r);
    r = resp(200, NULL, "Vary", "*");
    CHECK(!tn_url_cache_storable(get, r));
    tn_response_free(r);

    /* no-cache is stored but never fresh; Expires and heuristic lifetimes */
    r = resp(200, "no-cache", "ETag", "\"v1\"");
    CHECK(tn_url_cache_store(c, get, r, (const uint8_t *)"abc", 3, now));
    e = tn_url_cache_lookup(c, "https://h.test/x");
    CHECK(e && !tn_url_cache_is_fresh(e, now) && strcmp(tn_cache_entry_etag(e), "\"v1\"") == 0);
    tn_response_free(r);

    tn_headers h;
    tn_headers_init(&h);
    tn_headers_add(&h, "Date", "Fri, 15 Jan 2027 08:00:00 GMT");
    tn_headers_add(&h, "Expires", "Fri, 15 Jan 2027 08:10:00 GMT");
    r = tn_response_new("https://h.test/x", 200, "HTTP/1.1", &h);
    CHECK(tn_url_cache_store(c, get, r, (const uint8_t *)"abc", 3, now));
    e = tn_url_cache_lookup(c, "https://h.test/x");
    CHECK(e && tn_url_cache_is_fresh(e, now + 599) && !tn_url_cache_is_fresh(e, now + 600));
    tn_response_free(r);
    tn_headers_clear(&h);

    tn_headers_add(&h, "Date", "Fri, 15 Jan 2027 08:00:00 GMT");
    tn_headers_add(&h, "Last-Modified", "Fri, 15 Jan 2027 07:00:00 GMT");
    r = tn_response_new("https://h.test/x", 200, "HTTP/1.1", &h);
    CHECK(tn_url_cache_store(c, get, r, (const uint8_t *)"abc", 3, now));
    e = tn_url_cache_lookup(c, "https://h.test/x");
    CHECK(e && tn_url_cache_is_fresh(e, now + 359) && !tn_url_cache_is_fresh(e, now + 360));
    tn_response_free(r);
    tn_headers_clear(&h);

    /* 304 refresh moves the stored time forward */
    tn_headers_add(&h, "Cache-Control", "max-age=10");
    tn_url_cache_revalidated(c, "https://h.test/x", &h, now + 1000);
    e = tn_url_cache_lookup(c, "https://h.test/x");
    CHECK(e && tn_url_cache_is_fresh(e, now + 1009) && !tn_url_cache_is_fresh(e, now + 1010));
    tn_headers_clear(&h);

    /* 5% entry limit and LRU eviction */
    static uint8_t big[6000];
    r = resp(200, "max-age=60", NULL, NULL);
    CHECK(!tn_url_cache_store(c, get, r, big, sizeof big, now));
    tn_url_cache_clear(c);
    char url[64];
    for (int i = 0; i < 40; i++) {
        snprintf(url, sizeof url, "https://h.test/%d", i);
        tn_request *g = tn_request_create(url);
        CHECK(tn_url_cache_store(c, g, r, big, 4000, now));
        tn_request_free(g);
        if (i == 0)
            continue;
        tn_url_cache_lookup(c, "https://h.test/0"); /* keep 0 recent */
    }
    CHECK(tn_url_cache_usage(c) <= 100000);
    CHECK(tn_url_cache_lookup(c, "https://h.test/0") != NULL);
    CHECK(tn_url_cache_lookup(c, "https://h.test/1") == NULL);
    tn_response_free(r);

    tn_request_free(get);
    tn_request_free(post);
    tn_url_cache_free(c);
}

static void urls(void)
{
    struct { const char *base, *ref, *want; } v[] = {
        {"https://h.test/a/b?q", "/c", "https://h.test/c"},
        {"https://h.test/a/b", "c", "https://h.test/a/c"},
        {"https://h.test/a/b", "../c", "https://h.test/c"},
        {"https://h.test:8443/a", "//o.test/x", "https://o.test/x"},
        {"https://h.test/a", "http://o.test/", "http://o.test/"},
    };
    for (size_t i = 0; i < sizeof v / sizeof *v; i++) {
        char *got = tn_url_resolve(v[i].base, v[i].ref);
        CHECK(got && strcmp(got, v[i].want) == 0);
        free(got);
    }
    tn_url u;
    CHECK(tn_url_parse("HTTPS://WWW.Example.TEST/Path", &u) == 0);
    CHECK(strcmp(u.host, "www.example.test") == 0 && u.port == 443 &&
          strcmp(u.path, "/Path") == 0);
    tn_url_free(&u);
    CHECK(tn_url_parse("not a url", &u) != 0);
}

static void errors(void)
{
    CHECK(tn_map_curl_error(CURLE_COULDNT_CONNECT) == -1004);
    CHECK(tn_map_curl_error(CURLE_COULDNT_RESOLVE_HOST) == -1003);
    CHECK(tn_map_curl_error(CURLE_OPERATION_TIMEDOUT) == -1001);
    CHECK(tn_map_curl_error(CURLE_PEER_FAILED_VERIFICATION) == -1202);
    CHECK(tn_map_curl_error(CURLE_SSL_CONNECT_ERROR) == -1200);
    CHECK(tn_map_curl_error(CURLE_UNSUPPORTED_PROTOCOL) == -1002);
    CHECK(strcmp(tn_url_error_name(-1202), "NSURLErrorServerCertificateUntrusted") == 0);

    tn_request *r = tn_request_create("https://h.test/");
    CHECK(tn_request_set_header(r, "X-A", "1") == 0);
    CHECK(tn_request_set_header(r, "x-a", "2") == 0);
    CHECK(strcmp(tn_request_header(r, "X-A"), "2") == 0 && r->headers.n == 1);
    CHECK(tn_request_set_header(r, "X-A", NULL) == 0 && !tn_request_header(r, "x-a"));
    for (int i = 0; i < TN_MAX_HEADERS; i++) {
        char name[16];
        snprintf(name, sizeof name, "H%d", i);
        CHECK(tn_request_set_header(r, name, "v") == 0);
    }
    CHECK(tn_request_set_header(r, "overflow", "v") == -1);
    tn_request_free(r);
}

int main(void)
{
    curl_global_init(CURL_GLOBAL_DEFAULT);
    cookies();
    cache();
    urls();
    errors();
    curl_global_cleanup();
    if (failures) {
        printf("FAIL unit %d of %d checks\n", failures, checks);
        return 1;
    }
    printf("PASS unit %d checks\n", checks);
    return 0;
}
