/* N07 session engine: NSURLSession task semantics over libcurl's multi API.
 * Original Tirol code (Apache-2.0).
 *
 * libcurl moves bytes (HTTP/1.1, HTTP/2 through nghttp2, TLS through
 * OpenSSL). Everything NSURLSession decides is done here instead of in
 * libcurl: redirects (one easy handle per hop, so the delegate and the cookie
 * store see every hop), cookies, caching and server trust. libcurl's own
 * peer verification is switched off and replaced by a certificate-verify
 * callback that asks the S02 trust interface and then the delegate, so a
 * chain is accepted only by tn_trust_fn or an explicit UseCredential.
 *
 * Concurrency: everything runs on the thread that calls tn_session_step().
 * libcurl callbacks fire inside curl_multi_perform() on that thread; they
 * never free or detach easy handles. Cancellation requested from a callback
 * is recorded and applied after curl_multi_perform() returns. */
#include "internal.h"

#include <curl/curl.h>
#include <openssl/ssl.h>
#include <openssl/x509.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define TN_MAX_REDIRECTS 16
#define TN_MAX_CHAIN 16
#define TN_MAX_REDIRECT_BODY (1u << 20)

struct tn_task {
    tn_session *s;
    unsigned id;
    tn_task_kind kind;
    tn_task_state state;
    int resumed, started, cancel_requested;
    tn_request *orig, *cur;
    tn_response *resp;
    int error;
    void *user;

    CURL *easy;
    struct curl_slist *slist;
    /* per hop */
    tn_headers hh;
    int hop_status;
    char hop_proto[16];
    int hop_final, hop_redirect, hop_304, conditional;
    int trust_rejected, challenge_cancelled, response_cancelled;
    int cache_candidate, write_failed;
    uint8_t *buf;
    size_t len, cap;
    int64_t sent_reported;
    /* task */
    int redirects;
    FILE *dl;
    char *dl_path;
    int64_t written;
};

struct tn_session {
    tn_session_config cfg;
    tn_delegate d;
    void *dctx;
    CURLM *multi;
    tn_task **tasks;
    size_t n, cap;
    unsigned next_id;
    char *temp_dir, *user_agent;
    int openssl;
};

static int64_t now_of(tn_session *s)
{
    return s->cfg.now ? s->cfg.now(s->cfg.now_ctx) : (int64_t)time(NULL);
}

void tn_session_config_default(tn_session_config *c)
{
    memset(c, 0, sizeof *c);
    c->should_set_cookies = 1;
    c->request_timeout = 60;
    c->allow_http2 = 1;
}

tn_session *tn_session_create(const tn_session_config *c, const tn_delegate *d,
                              void *dctx)
{
    static int global;
    if (!global) {
        if (curl_global_init(CURL_GLOBAL_DEFAULT) != CURLE_OK)
            return NULL;
        global = 1;
    }
    tn_session *s = calloc(1, sizeof *s);
    if (!s)
        return NULL;
    s->cfg = *c;
    if (d)
        s->d = *d;
    s->dctx = dctx;
    const char *tmp = c->temp_dir ? c->temp_dir : getenv("TMPDIR");
    s->temp_dir = tn_strdup(tmp && *tmp ? tmp : "/tmp");
    s->user_agent = tn_strdup(c->user_agent ? c->user_agent : "CFNetwork-tirol/0");
    s->multi = curl_multi_init();
    const curl_version_info_data *v = curl_version_info(CURLVERSION_NOW);
    s->openssl = v->ssl_version && strncmp(v->ssl_version, "OpenSSL/", 8) == 0;
    if (!s->temp_dir || !s->user_agent || !s->multi) {
        free(s->temp_dir);
        free(s->user_agent);
        if (s->multi)
            curl_multi_cleanup(s->multi);
        free(s);
        return NULL;
    }
    return s;
}

/* ---- task objects ------------------------------------------------------- */

static tn_task *task_new(tn_session *s, tn_task_kind kind, const tn_request *r)
{
    if (!s || !r)
        return NULL;
    if (s->n == s->cap) {
        size_t cap = s->cap ? s->cap * 2 : 8;
        tn_task **v = realloc(s->tasks, cap * sizeof *v);
        if (!v)
            return NULL;
        s->tasks = v;
        s->cap = cap;
    }
    tn_task *t = calloc(1, sizeof *t);
    if (!t)
        return NULL;
    t->s = s;
    t->id = ++s->next_id;
    t->kind = kind;
    t->state = TN_TASK_SUSPENDED;
    t->orig = tn_request_copy(r);
    t->cur = tn_request_copy(r);
    tn_headers_init(&t->hh);
    if (!t->orig || !t->cur) {
        tn_request_free(t->orig);
        tn_request_free(t->cur);
        free(t);
        return NULL;
    }
    s->tasks[s->n++] = t;
    return t;
}

tn_task *tn_session_data_task(tn_session *s, const tn_request *r)
{
    return task_new(s, TN_TASK_DATA, r);
}

tn_task *tn_session_download_task(tn_session *s, const tn_request *r)
{
    return task_new(s, TN_TASK_DOWNLOAD, r);
}

tn_task *tn_session_upload_task(tn_session *s, const tn_request *r,
                                const void *body, size_t len)
{
    tn_task *t = task_new(s, TN_TASK_UPLOAD, r);
    if (t && (tn_request_set_body(t->cur, body, len) ||
              tn_request_set_body(t->orig, body, len)))
        t->error = TN_URL_ERR_UNKNOWN; /* reported on resume */
    return t;
}

void tn_task_resume(tn_task *t)
{
    if (t->state == TN_TASK_SUSPENDED) {
        t->state = TN_TASK_RUNNING;
        t->resumed = 1;
    }
}

void tn_task_cancel(tn_task *t)
{
    if (t->state == TN_TASK_COMPLETED)
        return;
    t->cancel_requested = 1;
    t->state = TN_TASK_CANCELING;
}

tn_task_state tn_task_state_get(const tn_task *t) { return t->state; }
unsigned tn_task_identifier(const tn_task *t) { return t->id; }
tn_task_kind tn_task_kind_get(const tn_task *t) { return t->kind; }
const tn_request *tn_task_original_request(const tn_task *t) { return t->orig; }
const tn_request *tn_task_current_request(const tn_task *t) { return t->cur; }
const tn_response *tn_task_response(const tn_task *t) { return t->resp; }
int tn_task_error(const tn_task *t) { return t->error; }
void tn_task_set_user(tn_task *t, void *user) { t->user = user; }
void *tn_task_user(const tn_task *t) { return t->user; }

/* ---- hop state ------------------------------------------------------------- */

static void buf_reset(tn_task *t)
{
    free(t->buf);
    t->buf = NULL;
    t->len = t->cap = 0;
}

static int buf_add(tn_task *t, const void *p, size_t n, size_t limit)
{
    if (t->len + n < t->len || t->len + n > limit)
        return -1;
    if (t->len + n > t->cap) {
        size_t cap = t->cap ? t->cap : 4096;
        while (cap < t->len + n)
            cap *= 2;
        uint8_t *b = realloc(t->buf, cap);
        if (!b)
            return -1;
        t->buf = b;
        t->cap = cap;
    }
    memcpy(t->buf + t->len, p, n);
    t->len += n;
    return 0;
}

static void easy_release(tn_task *t)
{
    if (t->easy) {
        curl_multi_remove_handle(t->s->multi, t->easy);
        curl_easy_cleanup(t->easy);
        t->easy = NULL;
    }
    curl_slist_free_all(t->slist);
    t->slist = NULL;
}

static void dl_discard(tn_task *t)
{
    if (t->dl) {
        fclose(t->dl);
        t->dl = NULL;
    }
    if (t->dl_path) {
        unlink(t->dl_path);
        free(t->dl_path);
        t->dl_path = NULL;
    }
}

static void finish(tn_task *t, int error)
{
    if (t->state == TN_TASK_COMPLETED)
        return;
    easy_release(t);
    dl_discard(t);
    buf_reset(t);
    tn_headers_clear(&t->hh);
    t->state = TN_TASK_COMPLETED;
    t->error = error;
    if (t->s->d.did_complete)
        t->s->d.did_complete(t->s->dctx, t, error);
}

static int dl_open(tn_task *t)
{
    size_t n = strlen(t->s->temp_dir) + 40;
    t->dl_path = malloc(n);
    if (!t->dl_path)
        return -1;
    snprintf(t->dl_path, n, "%s/CFNetworkDownload_XXXXXX.tmp", t->s->temp_dir);
    int fd = mkstemps(t->dl_path, 4);
    if (fd < 0) {
        free(t->dl_path);
        t->dl_path = NULL;
        return -1;
    }
    t->dl = fdopen(fd, "wb");
    if (!t->dl) {
        close(fd);
        dl_discard(t);
        return -1;
    }
    t->written = 0;
    return 0;
}

static int dl_write(tn_task *t, const void *p, size_t n)
{
    if (n && fwrite(p, 1, n, t->dl) != n)
        return -1;
    t->written += (int64_t)n;
    if (t->s->d.did_write_data)
        t->s->d.did_write_data(t->s->dctx, t, (int64_t)n, t->written,
                               tn_response_expected_length(t->resp));
    return 0;
}

/* Download tasks hand the file over once, then remove it (Mac semantics). */
static int dl_complete(tn_task *t)
{
    int rc = fclose(t->dl);
    t->dl = NULL;
    if (rc)
        return TN_URL_ERR_CANNOT_WRITE_TO_FILE;
    if (t->s->d.did_finish_downloading)
        t->s->d.did_finish_downloading(t->s->dctx, t, t->dl_path);
    unlink(t->dl_path);
    free(t->dl_path);
    t->dl_path = NULL;
    return TN_URL_OK;
}

static void set_response(tn_task *t, tn_response *r)
{
    tn_response_free(t->resp);
    t->resp = r;
}

/* Delivers a complete response and body without network I/O: cached
 * responses and a redirect the delegate refused. Takes ownership of r. */
static void deliver_whole(tn_task *t, tn_response *r, const uint8_t *body,
                          size_t len)
{
    tn_session *s = t->s;
    if (!r) {
        finish(t, TN_URL_ERR_UNKNOWN);
        return;
    }
    set_response(t, r);
    if (s->d.did_receive_response &&
        s->d.did_receive_response(s->dctx, t, r) == TN_RESPONSE_CANCEL) {
        finish(t, TN_URL_ERR_CANCELLED);
        return;
    }
    if (t->kind == TN_TASK_DOWNLOAD) {
        int err = TN_URL_ERR_CANNOT_WRITE_TO_FILE;
        if (!dl_open(t) && !dl_write(t, body, len))
            err = dl_complete(t);
        finish(t, err);
        return;
    }
    if (len && s->d.did_receive_data)
        s->d.did_receive_data(s->dctx, t, body, len);
    finish(t, TN_URL_OK);
}

/* ---- libcurl callbacks ----------------------------------------------------- */

static int verify_cb(X509_STORE_CTX *x, void *arg)
{
    tn_task *t = arg;
    tn_session *s = t->s;
    tn_cert certs[TN_MAX_CHAIN];
    unsigned char *der[TN_MAX_CHAIN];
    size_t n = 0;
    X509 *leaf = X509_STORE_CTX_get0_cert(x);
    STACK_OF(X509) *rest = X509_STORE_CTX_get0_untrusted(x);
    for (int i = -1; n < TN_MAX_CHAIN; i++) {
        X509 *c;
        if (i < 0)
            c = leaf;
        else if (rest && i < sk_X509_num(rest))
            c = sk_X509_value(rest, i);
        else
            break;
        if (!c || (i >= 0 && leaf && X509_cmp(c, leaf) == 0))
            continue;
        der[n] = NULL;
        int len = i2d_X509(c, &der[n]);
        if (len <= 0)
            break;
        certs[n].der = der[n];
        certs[n].len = (size_t)len;
        n++;
    }
    tn_url u;
    int trusted = 0, ok = 0;
    const char *host = "";
    int parsed = tn_url_parse(t->cur->url, &u) == 0;
    if (parsed)
        host = u.host;
    if (n && parsed && s->cfg.trust)
        trusted = s->cfg.trust(s->cfg.trust_ctx, certs, n, host) == 1;
    tn_challenge_disposition d = TN_CHALLENGE_PERFORM_DEFAULT;
    if (s->d.server_trust)
        d = s->d.server_trust(s->dctx, t, host, trusted);
    switch (d) {
    case TN_CHALLENGE_USE_CREDENTIAL:
        ok = n > 0;
        break;
    case TN_CHALLENGE_CANCEL:
        t->challenge_cancelled = 1;
        break;
    default:
        ok = trusted;
    }
    if (!ok && !t->challenge_cancelled)
        t->trust_rejected = 1;
    if (!ok)
        X509_STORE_CTX_set_error(x, X509_V_ERR_CERT_UNTRUSTED);
    for (size_t i = 0; i < n; i++)
        OPENSSL_free(der[i]);
    if (parsed)
        tn_url_free(&u);
    return ok;
}

static CURLcode sslctx_cb(CURL *easy, void *ctx, void *arg)
{
    (void)easy;
    SSL_CTX_set_verify((SSL_CTX *)ctx, SSL_VERIFY_PEER, NULL);
    SSL_CTX_set_cert_verify_callback((SSL_CTX *)ctx, verify_cb, arg);
    return CURLE_OK;
}

static int is_redirect(int status)
{
    return status == 301 || status == 302 || status == 303 || status == 307 ||
           status == 308;
}

/* Returns 0 to continue, -1 to abort the transfer. */
static int headers_done(tn_task *t)
{
    tn_session *s = t->s;
    if (s->cfg.cookies && s->cfg.should_set_cookies) {
        int64_t now = now_of(s);
        for (size_t i = 0; i < t->hh.n; i++)
            if (tn_strcaseeq(t->hh.name[i], "Set-Cookie"))
                tn_cookie_store_set_from_header(s->cfg.cookies, t->cur->url,
                                                t->hh.value[i], now);
    }
    if (is_redirect(t->hop_status) && tn_headers_get(&t->hh, "Location")) {
        t->hop_redirect = 1;
        return 0;
    }
    if (t->conditional && t->hop_status == 304) {
        t->hop_304 = 1;
        return 0;
    }
    tn_response *r = tn_response_new(t->cur->url, t->hop_status, t->hop_proto,
                                     &t->hh);
    if (!r)
        return -1;
    set_response(t, r);
    t->cache_candidate = s->cfg.cache && tn_url_cache_storable(t->cur, r);
    if (s->d.did_receive_response &&
        s->d.did_receive_response(s->dctx, t, r) == TN_RESPONSE_CANCEL) {
        t->response_cancelled = 1;
        return -1;
    }
    if (t->kind == TN_TASK_DOWNLOAD && dl_open(t)) {
        t->write_failed = 1;
        return -1;
    }
    t->hop_final = 1;
    return 0;
}

static size_t header_cb(char *p, size_t size, size_t n, void *arg)
{
    tn_task *t = arg;
    size_t len = size * n;
    if (t->cancel_requested)
        return 0;
    if (len >= 5 && memcmp(p, "HTTP/", 5) == 0) {
        tn_headers_clear(&t->hh);
        t->hop_final = t->hop_redirect = t->hop_304 = 0;
        size_t v = strcspn(p, " \r\n");
        snprintf(t->hop_proto, sizeof t->hop_proto, "%.*s", (int)v, p);
        t->hop_status = (v < len) ? atoi(p + v + 1) : 0;
        return len;
    }
    if ((len == 2 && p[0] == '\r') || (len == 1 && p[0] == '\n')) {
        if (t->hop_status >= 100 && t->hop_status < 200)
            return len; /* interim response */
        return headers_done(t) ? 0 : len;
    }
    const char *colon = memchr(p, ':', len);
    if (!colon || colon == p)
        return len; /* folded or malformed line: ignored */
    char *name = tn_strndup(p, (size_t)(colon - p));
    const char *v = colon + 1, *end = p + len;
    while (v < end && (*v == ' ' || *v == '\t'))
        v++;
    while (end > v && (end[-1] == '\r' || end[-1] == '\n' || end[-1] == ' '))
        end--;
    char *value = tn_strndup(v, (size_t)(end - v));
    int rc = name && value ? tn_headers_add(&t->hh, name, value) : -1;
    free(name);
    free(value);
    return rc ? 0 : len;
}

static size_t write_cb(char *p, size_t size, size_t n, void *arg)
{
    tn_task *t = arg;
    tn_session *s = t->s;
    size_t len = size * n;
    if (t->cancel_requested)
        return 0;
    if (t->hop_redirect)
        return buf_add(t, p, len, TN_MAX_REDIRECT_BODY) ? 0 : len;
    if (t->hop_304 || !t->hop_final)
        return len;
    if (t->cache_candidate && buf_add(t, p, len, tn_url_cache_entry_limit(s->cfg.cache))) {
        t->cache_candidate = 0;
        buf_reset(t);
    }
    if (t->kind == TN_TASK_DOWNLOAD) {
        if (dl_write(t, p, len)) {
            t->write_failed = 1;
            return 0;
        }
    } else if (s->d.did_receive_data) {
        s->d.did_receive_data(s->dctx, t, p, len);
    }
    return t->cancel_requested ? 0 : len;
}

static int xfer_cb(void *arg, curl_off_t dt, curl_off_t dn, curl_off_t ut,
                   curl_off_t un)
{
    tn_task *t = arg;
    (void)dt;
    (void)dn;
    (void)ut;
    if (t->cancel_requested)
        return 1;
    if (un > t->sent_reported && t->s->d.did_send_body) {
        t->s->d.did_send_body(t->s->dctx, t, un - t->sent_reported, un,
                              (int64_t)t->cur->body_len);
    }
    if (un > t->sent_reported)
        t->sent_reported = un;
    return t->cancel_requested;
}

/* ---- hops ----------------------------------------------------------------- */

static int add_header(tn_task *t, const char *name, const char *value)
{
    size_t n = strlen(name) + strlen(value) + 3;
    char *line = malloc(n);
    if (!line)
        return -1;
    if (*value)
        snprintf(line, n, "%s: %s", name, value);
    else
        snprintf(line, n, "%s;", name); /* libcurl: send an empty field */
    struct curl_slist *l = curl_slist_append(t->slist, line);
    free(line);
    if (!l)
        return -1;
    t->slist = l;
    return 0;
}

static int suppress_header(tn_task *t, const char *name)
{
    size_t n = strlen(name) + 2;
    char *line = malloc(n);
    if (!line)
        return -1;
    snprintf(line, n, "%s:", name);
    struct curl_slist *l = curl_slist_append(t->slist, line);
    free(line);
    if (!l)
        return -1;
    t->slist = l;
    return 0;
}

static int start_transfer(tn_task *t, const char *inm, const char *ims)
{
    tn_session *s = t->s;
    tn_request *r = t->cur;
    tn_url u;
    if (tn_url_parse(r->url, &u))
        return TN_URL_ERR_BAD_URL;
    int https = tn_strcaseeq(u.scheme, "https");
    int http = tn_strcaseeq(u.scheme, "http");
    tn_url_free(&u);
    if (!https && !http)
        return TN_URL_ERR_UNSUPPORTED_URL;
    if (https && !s->openssl)
        return TN_URL_ERR_SECURE_CONNECTION_FAILED;

    CURL *e = curl_easy_init();
    if (!e)
        return TN_URL_ERR_UNKNOWN;
    t->easy = e;
    int bad = 0;
    for (size_t i = 0; i < r->headers.n; i++)
        bad |= add_header(t, r->headers.name[i], r->headers.value[i]);
    if (s->cfg.cookies && s->cfg.should_set_cookies &&
        !tn_headers_get(&r->headers, "Cookie")) {
        char *c = tn_cookie_store_header_for_url(s->cfg.cookies, r->url,
                                                 now_of(s));
        if (!c)
            bad = 1;
        else if (*c)
            bad |= add_header(t, "Cookie", c);
        free(c);
    }
    if (inm)
        bad |= add_header(t, "If-None-Match", inm);
    if (ims)
        bad |= add_header(t, "If-Modified-Since", ims);
    if (!tn_headers_get(&r->headers, "Expect"))
        bad |= suppress_header(t, "Expect");
    if (r->body_len && !tn_headers_get(&r->headers, "Content-Type"))
        bad |= suppress_header(t, "Content-Type");
    if (bad)
        return TN_URL_ERR_UNKNOWN;

    double timeout = r->timeout > 0 ? r->timeout : s->cfg.request_timeout;
    if (timeout <= 0)
        timeout = 60;
    long ms = (long)(timeout * 1000);

    curl_easy_setopt(e, CURLOPT_URL, r->url);
    curl_easy_setopt(e, CURLOPT_PROTOCOLS_STR, "http,https");
    curl_easy_setopt(e, CURLOPT_NOSIGNAL, 1L);
    curl_easy_setopt(e, CURLOPT_PRIVATE, t);
    curl_easy_setopt(e, CURLOPT_HTTPHEADER, t->slist);
    curl_easy_setopt(e, CURLOPT_USERAGENT, s->user_agent);
    curl_easy_setopt(e, CURLOPT_ACCEPT_ENCODING, "");
    curl_easy_setopt(e, CURLOPT_FOLLOWLOCATION, 0L);
    curl_easy_setopt(e, CURLOPT_HTTP_VERSION,
                     s->cfg.allow_http2 ? (long)CURL_HTTP_VERSION_2TLS
                                        : (long)CURL_HTTP_VERSION_1_1);
    curl_easy_setopt(e, CURLOPT_CONNECTTIMEOUT_MS, ms);
    curl_easy_setopt(e, CURLOPT_LOW_SPEED_LIMIT, 1L);
    curl_easy_setopt(e, CURLOPT_LOW_SPEED_TIME, (long)(timeout + 0.999));
    curl_easy_setopt(e, CURLOPT_HEADERFUNCTION, header_cb);
    curl_easy_setopt(e, CURLOPT_HEADERDATA, t);
    curl_easy_setopt(e, CURLOPT_WRITEFUNCTION, write_cb);
    curl_easy_setopt(e, CURLOPT_WRITEDATA, t);
    curl_easy_setopt(e, CURLOPT_XFERINFOFUNCTION, xfer_cb);
    curl_easy_setopt(e, CURLOPT_XFERINFODATA, t);
    curl_easy_setopt(e, CURLOPT_NOPROGRESS, 0L);
    if (https) {
        /* Trust is decided by verify_cb alone (see file comment). */
        curl_easy_setopt(e, CURLOPT_SSL_VERIFYPEER, 0L);
        curl_easy_setopt(e, CURLOPT_SSL_VERIFYHOST, 0L);
        curl_easy_setopt(e, CURLOPT_SSL_SESSIONID_CACHE, 0L);
        curl_easy_setopt(e, CURLOPT_SSL_CTX_FUNCTION, sslctx_cb);
        curl_easy_setopt(e, CURLOPT_SSL_CTX_DATA, t);
    }
    if (strcmp(r->method, "HEAD") == 0) {
        curl_easy_setopt(e, CURLOPT_NOBODY, 1L);
    } else if (r->body_len || strcmp(r->method, "POST") == 0) {
        curl_easy_setopt(e, CURLOPT_POSTFIELDSIZE_LARGE, (curl_off_t)r->body_len);
        curl_easy_setopt(e, CURLOPT_POSTFIELDS, r->body_len ? (char *)r->body : "");
        if (strcmp(r->method, "POST"))
            curl_easy_setopt(e, CURLOPT_CUSTOMREQUEST, r->method);
    } else if (strcmp(r->method, "GET")) {
        curl_easy_setopt(e, CURLOPT_CUSTOMREQUEST, r->method);
    }
    if (curl_multi_add_handle(s->multi, e) != CURLM_OK)
        return TN_URL_ERR_UNKNOWN;
    return TN_URL_OK;
}

static void start_hop(tn_task *t)
{
    tn_session *s = t->s;
    tn_request *r = t->cur;
    buf_reset(t);
    tn_headers_clear(&t->hh);
    t->hop_status = 0;
    t->hop_final = t->hop_redirect = t->hop_304 = t->conditional = 0;
    t->trust_rejected = t->challenge_cancelled = t->response_cancelled = 0;
    t->cache_candidate = t->write_failed = 0;
    t->sent_reported = 0;

    tn_cache_policy policy = r->cache_policy_set ? r->cache_policy
                                                 : s->cfg.cache_policy;
    const char *inm = NULL, *ims = NULL;
    int get = strcmp(r->method, "GET") == 0;
    if (s->cfg.cache && get && policy != TN_CACHE_RELOAD_IGNORING_LOCAL) {
        const tn_cache_entry *e = tn_url_cache_lookup(s->cfg.cache, r->url);
        tn_cache_control cc;
        tn_cache_control_parse(&r->headers, &cc);
        if (e && (policy != TN_CACHE_USE_PROTOCOL_POLICY ||
                  (!cc.no_cache && tn_url_cache_is_fresh(e, now_of(s))))) {
            size_t len;
            const uint8_t *body = tn_cache_entry_body(e, &len);
            deliver_whole(t, tn_cache_entry_response(e), body, len);
            return;
        }
        if (e && !tn_headers_get(&r->headers, "If-None-Match") &&
            !tn_headers_get(&r->headers, "If-Modified-Since")) {
            inm = tn_cache_entry_etag(e);
            ims = tn_cache_entry_last_modified(e);
            t->conditional = inm || ims;
        }
    }
    if (policy == TN_CACHE_RETURN_DONT_LOAD) {
        finish(t, TN_URL_ERR_RESOURCE_UNAVAILABLE);
        return;
    }
    int err = start_transfer(t, inm, ims);
    if (err)
        finish(t, err);
}

static void follow_redirect(tn_task *t)
{
    tn_session *s = t->s;
    tn_response *r3 = tn_response_new(t->cur->url, t->hop_status, t->hop_proto,
                                      &t->hh);
    if (!r3) {
        finish(t, TN_URL_ERR_UNKNOWN);
        return;
    }
    if (++t->redirects > TN_MAX_REDIRECTS) {
        set_response(t, r3);
        finish(t, TN_URL_ERR_HTTP_TOO_MANY_REDIRECTS);
        return;
    }
    char *next_url = tn_url_resolve(t->cur->url,
                                    tn_headers_get(&t->hh, "Location"));
    tn_request *proposed = next_url ? tn_request_copy(t->cur) : NULL;
    if (!proposed) {
        free(next_url);
        tn_response_free(r3);
        finish(t, TN_URL_ERR_BAD_SERVER_RESPONSE);
        return;
    }
    free(proposed->url);
    proposed->url = next_url;
    int status = t->hop_status;
    const char *m = proposed->method;
    if ((status == 303 && strcmp(m, "HEAD")) ||
        ((status == 301 || status == 302) && strcmp(m, "POST") == 0)) {
        tn_request_set_method(proposed, "GET");
        tn_request_set_body(proposed, NULL, 0);
        tn_headers_set(&proposed->headers, "Content-Type", NULL);
        tn_headers_set(&proposed->headers, "Content-Length", NULL);
    }
    tn_request *next = proposed;
    if (s->d.will_redirect) {
        next = s->d.will_redirect(s->dctx, t, r3, proposed);
        if (next != proposed)
            tn_request_free(proposed);
    }
    if (t->cancel_requested) {
        tn_request_free(next);
        tn_response_free(r3);
        finish(t, TN_URL_ERR_CANCELLED);
        return;
    }
    if (!next) {
        /* The delegate stopped here: the 3xx is the final response. */
        uint8_t *body = t->buf;
        size_t len = t->len;
        t->buf = NULL;
        t->len = t->cap = 0;
        easy_release(t);
        deliver_whole(t, r3, body, len);
        free(body);
        return;
    }
    tn_response_free(r3);
    easy_release(t);
    tn_request_free(t->cur);
    t->cur = next;
    start_hop(t);
}

static void hop_done(tn_task *t, CURLcode code)
{
    tn_session *s = t->s;
    if (t->cancel_requested || t->challenge_cancelled || t->response_cancelled) {
        finish(t, TN_URL_ERR_CANCELLED);
        return;
    }
    if (code != CURLE_OK) {
        int err = t->trust_rejected ? TN_URL_ERR_SERVER_CERTIFICATE_UNTRUSTED
                  : t->write_failed ? TN_URL_ERR_CANNOT_WRITE_TO_FILE
                                    : tn_map_curl_error(code);
        finish(t, err);
        return;
    }
    if (t->hop_redirect) {
        follow_redirect(t);
        return;
    }
    if (t->hop_304) {
        easy_release(t);
        tn_url_cache_revalidated(s->cfg.cache, t->cur->url, &t->hh, now_of(s));
        const tn_cache_entry *e = tn_url_cache_lookup(s->cfg.cache, t->cur->url);
        if (!e) {
            finish(t, TN_URL_ERR_BAD_SERVER_RESPONSE);
            return;
        }
        size_t len;
        const uint8_t *body = tn_cache_entry_body(e, &len);
        deliver_whole(t, tn_cache_entry_response(e), body, len);
        return;
    }
    if (!t->hop_final) {
        finish(t, TN_URL_ERR_BAD_SERVER_RESPONSE);
        return;
    }
    if (t->cache_candidate)
        tn_url_cache_store(s->cfg.cache, t->cur, t->resp, t->buf, t->len,
                           now_of(s));
    int err = TN_URL_OK;
    if (t->kind == TN_TASK_DOWNLOAD)
        err = dl_complete(t);
    finish(t, err);
}

static void apply_cancels(tn_session *s)
{
    for (size_t i = 0; i < s->n; i++) {
        tn_task *t = s->tasks[i];
        if (t->cancel_requested && t->state != TN_TASK_COMPLETED)
            finish(t, TN_URL_ERR_CANCELLED);
    }
}

int tn_session_step(tn_session *s, int timeout_ms)
{
    apply_cancels(s);
    for (size_t i = 0; i < s->n; i++) {
        tn_task *t = s->tasks[i];
        if (t->resumed && !t->started && t->state == TN_TASK_RUNNING) {
            t->started = 1;
            if (t->error)
                finish(t, t->error);
            else
                start_hop(t);
        }
    }
    int busy = 0;
    for (size_t i = 0; i < s->n; i++)
        busy |= s->tasks[i]->easy != NULL;
    if (busy) {
        int running = 0;
        curl_multi_poll(s->multi, NULL, 0, timeout_ms, NULL);
        curl_multi_perform(s->multi, &running);
        CURLMsg *msg;
        int left;
        while ((msg = curl_multi_info_read(s->multi, &left))) {
            if (msg->msg != CURLMSG_DONE)
                continue;
            tn_task *t = NULL;
            curl_easy_getinfo(msg->easy_handle, CURLINFO_PRIVATE, (char **)&t);
            if (t && t->easy == msg->easy_handle)
                hop_done(t, msg->data.result);
        }
    }
    apply_cancels(s);
    int active = 0;
    for (size_t i = 0; i < s->n; i++) {
        tn_task *t = s->tasks[i];
        active += t->state == TN_TASK_RUNNING || t->state == TN_TASK_CANCELING;
    }
    return active;
}

void tn_session_invalidate_and_cancel(tn_session *s)
{
    if (!s)
        return;
    for (size_t i = 0; i < s->n; i++)
        finish(s->tasks[i], TN_URL_ERR_CANCELLED);
    for (size_t i = 0; i < s->n; i++) {
        tn_task *t = s->tasks[i];
        tn_request_free(t->orig);
        tn_request_free(t->cur);
        tn_response_free(t->resp);
        free(t);
    }
    free(s->tasks);
    curl_multi_cleanup(s->multi);
    free(s->temp_dir);
    free(s->user_agent);
    free(s);
}
