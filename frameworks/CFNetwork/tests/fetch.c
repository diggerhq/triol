/* N07 scenario tool: the host analogue of the Mac-built fetch tool in the
 * ticket. Runs every scenario on one session driven by the run-loop stub and
 * prints a transcript with ports removed, compared with tests/expected.txt.
 * Original Tirol test code (Apache-2.0).
 *
 * usage: fetch CA.pem TRUSTED_PORT UNTRUSTED_PORT MISMATCH_PORT H2_PORT TMPDIR
 */
#include "runloop.h"
#include "tn_cfnetwork.h"
#include "trust_stub.h"

#include <openssl/evp.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

typedef struct {
    int refuse_redirect, use_credential, cancel_on_response;
    char body[4096];
    size_t body_len;
    int64_t sent_total, written_total;
    char download[160];
    int completed, error;
} scene;

static scene *cur;

static const char *path_of(const char *url)
{
    const char *p = strstr(url, "://");
    p = p ? strchr(p + 3, '/') : NULL;
    return p ? p : url;
}

static tn_request *on_redirect(void *ctx, tn_task *t, const tn_response *r,
                               tn_request *proposed)
{
    (void)ctx;
    (void)t;
    printf("  redirect %d %s -> %s %s\n", tn_response_status(r),
           path_of(tn_response_url(r)), tn_request_method(proposed),
           path_of(tn_request_url(proposed)));
    if (cur->refuse_redirect)
        return NULL; /* the session still owns and frees `proposed` */
    return proposed;
}

static tn_challenge_disposition on_trust(void *ctx, tn_task *t,
                                         const char *host, int trusted)
{
    (void)ctx;
    (void)t;
    printf("  challenge server-trust %s trusted=%d\n", host, trusted);
    return cur->use_credential ? TN_CHALLENGE_USE_CREDENTIAL
                               : TN_CHALLENGE_PERFORM_DEFAULT;
}

static tn_response_disposition on_response(void *ctx, tn_task *t,
                                           const tn_response *r)
{
    (void)ctx;
    (void)t;
    const char *mime = tn_response_mime_type(r);
    printf("  response %d %s %s %s length=%lld cache=%d\n", tn_response_status(r),
           tn_response_protocol(r), mime ? mime : "-", path_of(tn_response_url(r)),
           (long long)tn_response_expected_length(r), tn_response_from_cache(r));
    return cur->cancel_on_response ? TN_RESPONSE_CANCEL : TN_RESPONSE_ALLOW;
}

static void on_data(void *ctx, tn_task *t, const void *p, size_t n)
{
    (void)ctx;
    (void)t;
    size_t room = sizeof cur->body - 1 - cur->body_len;
    if (n > room)
        n = room;
    memcpy(cur->body + cur->body_len, p, n);
    cur->body_len += n;
    cur->body[cur->body_len] = 0;
}

static void on_sent(void *ctx, tn_task *t, int64_t sent, int64_t total,
                    int64_t expected)
{
    (void)ctx;
    (void)t;
    (void)sent;
    (void)expected;
    cur->sent_total = total;
}

static void on_written(void *ctx, tn_task *t, int64_t n, int64_t total,
                       int64_t expected)
{
    (void)ctx;
    (void)t;
    (void)n;
    (void)expected;
    cur->written_total = total;
}

static void on_downloaded(void *ctx, tn_task *t, const char *path)
{
    (void)ctx;
    (void)t;
    snprintf(cur->download, sizeof cur->download, "%s", path);
    FILE *f = fopen(path, "rb");
    unsigned char md[32], buf[8192];
    unsigned len = 0;
    long total = 0;
    EVP_MD_CTX *h = EVP_MD_CTX_new();
    EVP_DigestInit_ex(h, EVP_sha256(), NULL);
    size_t n;
    while (f && (n = fread(buf, 1, sizeof buf, f)) > 0) {
        EVP_DigestUpdate(h, buf, n);
        total += (long)n;
    }
    EVP_DigestFinal_ex(h, md, &len);
    EVP_MD_CTX_free(h);
    if (f)
        fclose(f);
    const char *base = strrchr(path, '/');
    printf("  downloaded %s bytes=%ld sha256=", strncmp(base ? base + 1 : path,
           "CFNetworkDownload_", 18) == 0 ? "CFNetworkDownload_*.tmp" : path, total);
    for (unsigned i = 0; i < len; i++)
        printf("%02x", md[i]);
    printf("\n");
}

static void on_complete(void *ctx, tn_task *t, int error)
{
    (void)ctx;
    (void)t;
    cur->completed = 1;
    cur->error = error;
}

static int step_source(void *ctx, int timeout_ms)
{
    return tn_session_step(ctx, timeout_ms);
}

static tn_session *session;
static char base[64], untrusted[64], mismatch[64], h2[64];

static void finish_scene(scene *s, tn_task *t)
{
    if (s->body_len)
        printf("  body %s", s->body);
    if (s->sent_total)
        printf("  sent %lld\n", (long long)s->sent_total);
    if (s->written_total)
        printf("  written %lld\n", (long long)s->written_total);
    if (s->download[0])
        printf("  file-removed %s\n", access(s->download, F_OK) ? "yes" : "no");
    printf("  complete %d %s state=%d\n", s->error, tn_url_error_name(s->error),
           tn_task_state_get(t));
}

static void run(const char *title, scene *s, tn_task *t)
{
    printf("%s\n", title);
    cur = s;
    tn_task_resume(t);
    if (rl_run(20) != 0)
        printf("  TIMEOUT\n");
    if (!s->completed)
        printf("  NOT COMPLETED\n");
    finish_scene(s, t);
}

static tn_task *get(tn_task_kind kind, const char *root, const char *path,
                    tn_cache_policy *policy)
{
    char url[160];
    snprintf(url, sizeof url, "%s%s", root, path);
    tn_request *r = tn_request_create(url);
    if (policy)
        tn_request_set_cache_policy(r, *policy);
    tn_task *t = kind == TN_TASK_DOWNLOAD ? tn_session_download_task(session, r)
                                          : tn_session_data_task(session, r);
    tn_request_free(r);
    return t;
}

static void print_cookie(void *ctx, const tn_cookie_info *c)
{
    (void)ctx;
    printf("  cookie %s %s %s=%s%s%s%s%s\n", c->domain, c->path, c->name,
           c->value, c->host_only ? " host-only" : "", c->secure ? " secure" : "",
           c->http_only ? " httponly" : "", c->expires ? " persistent" : "");
}

int main(int argc, char **argv)
{
    if (argc != 7) {
        fprintf(stderr, "usage: fetch CA TRUSTED UNTRUSTED MISMATCH H2 TMPDIR\n");
        return 2;
    }
    setvbuf(stdout, NULL, _IOLBF, 0);
    trust_stub *anchors = trust_stub_load(argv[1]);
    if (!anchors) {
        fprintf(stderr, "cannot load anchors\n");
        return 2;
    }
    snprintf(base, sizeof base, "https://localhost:%s", argv[2]);
    snprintf(untrusted, sizeof untrusted, "https://localhost:%s", argv[3]);
    snprintf(mismatch, sizeof mismatch, "https://localhost:%s", argv[4]);
    snprintf(h2, sizeof h2, "https://localhost:%s", argv[5]);

    tn_cookie_store *jar = tn_cookie_store_create();
    tn_url_cache *cache = tn_url_cache_create(4u << 20);
    tn_session_config cfg;
    tn_session_config_default(&cfg);
    cfg.cookies = jar;
    cfg.cache = cache;
    cfg.trust = trust_stub_evaluate;
    cfg.trust_ctx = anchors;
    cfg.temp_dir = argv[6];
    cfg.request_timeout = 10;
    tn_delegate d = {on_redirect, on_trust, on_response, on_data, on_sent,
                     on_written, on_downloaded, on_complete};
    session = tn_session_create(&cfg, &d, NULL);
    rl_add_source(step_source, session);

    scene s1 = {0};
    run("redirects-and-cookies GET /start", &s1, get(TN_TASK_DATA, base, "/start", NULL));
    printf("cookie-store count=%zu\n", tn_cookie_store_count(jar, 0));
    tn_cookie_store_each(jar, 0, print_cookie, NULL);

    scene s2 = {0};
    run("download GET /file", &s2, get(TN_TASK_DOWNLOAD, base, "/file", NULL));

    unsigned char up[5000];
    for (size_t i = 0; i < sizeof up; i++)
        up[i] = (unsigned char)(i % 13 + 'a');
    char url[160];
    snprintf(url, sizeof url, "%s/upload", base);
    tn_request *r = tn_request_create(url);
    tn_request_set_method(r, "POST");
    scene s3 = {0};
    run("upload POST /upload", &s3, tn_session_upload_task(session, r, up, sizeof up));
    tn_request_free(r);

    snprintf(url, sizeof url, "%s/post-303", base);
    r = tn_request_create(url);
    tn_request_set_method(r, "POST");
    tn_request_set_body(r, "x=1", 3);
    scene s4 = {0};
    run("see-other POST /post-303", &s4, tn_session_data_task(session, r));
    tn_request_free(r);

    scene s5 = {0}, s6 = {0};
    run("cache GET /cached (1)", &s5, get(TN_TASK_DATA, base, "/cached", NULL));
    run("cache GET /cached (2)", &s6, get(TN_TASK_DATA, base, "/cached", NULL));
    scene s7 = {0}, s8 = {0};
    run("revalidate GET /etag (1)", &s7, get(TN_TASK_DATA, base, "/etag", NULL));
    run("revalidate GET /etag (2)", &s8, get(TN_TASK_DATA, base, "/etag", NULL));
    scene s9 = {0}, s10 = {0};
    run("no-store GET /nostore (1)", &s9, get(TN_TASK_DATA, base, "/nostore", NULL));
    run("no-store GET /nostore (2)", &s10, get(TN_TASK_DATA, base, "/nostore", NULL));
    tn_cache_policy only = TN_CACHE_RETURN_DONT_LOAD;
    scene s11 = {0};
    run("cache-only miss GET /never", &s11, get(TN_TASK_DATA, base, "/never", &only));
    tn_cache_policy reload = TN_CACHE_RELOAD_IGNORING_LOCAL;
    scene s12 = {0};
    run("server hits GET /hits", &s12, get(TN_TASK_DATA, base, "/hits", &reload));

    scene s13 = {0};
    run("redirect limit GET /loop", &s13, get(TN_TASK_DATA, base, "/loop", NULL));
    scene s14 = {.refuse_redirect = 1};
    run("redirect refused GET /post-303", &s14, get(TN_TASK_DATA, base, "/post-303", NULL));
    scene s15 = {.cancel_on_response = 1};
    run("cancel on response GET /slow", &s15, get(TN_TASK_DATA, base, "/slow", NULL));
    scene s16 = {0};
    tn_task *t16 = get(TN_TASK_DATA, base, "/final", NULL);
    tn_task_cancel(t16);
    run("cancel before start GET /final", &s16, t16);

    if (strcmp(argv[5], "0")) {
        scene s17 = {0};
        run("http2 GET /h2.txt", &s17, get(TN_TASK_DATA, h2, "/h2.txt", NULL));
    }

    scene s18 = {0};
    run("untrusted GET /final", &s18, get(TN_TASK_DATA, untrusted, "/final", NULL));
    scene s19 = {0};
    run("hostname mismatch GET /final", &s19, get(TN_TASK_DATA, mismatch, "/final", NULL));
    scene s20 = {.use_credential = 1};
    run("untrusted with UseCredential GET /method", &s20,
        get(TN_TASK_DATA, untrusted, "/method", NULL));
    printf("cookie-store count=%zu\n", tn_cookie_store_count(jar, 0));

    tn_session_invalidate_and_cancel(session);
    tn_url_cache_free(cache);
    tn_cookie_store_free(jar);
    trust_stub_free(anchors);
    return 0;
}
