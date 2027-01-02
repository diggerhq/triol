/* N07 host core: URL loading with NSURLSession semantics, as a plain C API.
 *
 * Original Tirol code (Apache-2.0). Names are Tirol's own (tn_*); the public
 * NSURLError and policy constants below are interface facts from Apple's
 * public documentation. The ObjC NSURLSession classes and the CFNetwork C
 * entry points bind onto this later (see README, proposed child N07-1).
 *
 * Threading: a session and its tasks belong to one thread. Delegate
 * callbacks run on the thread that calls tn_session_step(), which plays the
 * role of the session's delegate queue serviced by a run loop source (N03).
 */
#ifndef TN_CFNETWORK_H
#define TN_CFNETWORK_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* NSURLErrorDomain codes (public values). */
enum {
    TN_URL_OK = 0,
    TN_URL_ERR_UNKNOWN = -1,
    TN_URL_ERR_CANCELLED = -999,
    TN_URL_ERR_BAD_URL = -1000,
    TN_URL_ERR_TIMED_OUT = -1001,
    TN_URL_ERR_UNSUPPORTED_URL = -1002,
    TN_URL_ERR_CANNOT_FIND_HOST = -1003,
    TN_URL_ERR_CANNOT_CONNECT_TO_HOST = -1004,
    TN_URL_ERR_NETWORK_CONNECTION_LOST = -1005,
    TN_URL_ERR_HTTP_TOO_MANY_REDIRECTS = -1007,
    TN_URL_ERR_RESOURCE_UNAVAILABLE = -1008,
    TN_URL_ERR_BAD_SERVER_RESPONSE = -1011,
    TN_URL_ERR_CANNOT_WRITE_TO_FILE = -3003,
    TN_URL_ERR_SECURE_CONNECTION_FAILED = -1200,
    TN_URL_ERR_SERVER_CERTIFICATE_UNTRUSTED = -1202
};

/* NSURLRequestCachePolicy */
typedef enum {
    TN_CACHE_USE_PROTOCOL_POLICY = 0,
    TN_CACHE_RELOAD_IGNORING_LOCAL = 1,
    TN_CACHE_RETURN_ELSE_LOAD = 2,
    TN_CACHE_RETURN_DONT_LOAD = 3
} tn_cache_policy;

/* NSHTTPCookieAcceptPolicy */
typedef enum {
    TN_COOKIE_ACCEPT_ALWAYS = 0,
    TN_COOKIE_ACCEPT_NEVER = 1,
    TN_COOKIE_ACCEPT_MAIN_DOCUMENT_DOMAIN = 2
} tn_cookie_policy;

/* NSURLSessionAuthChallengeDisposition */
typedef enum {
    TN_CHALLENGE_USE_CREDENTIAL = 0,
    TN_CHALLENGE_PERFORM_DEFAULT = 1,
    TN_CHALLENGE_CANCEL = 2,
    TN_CHALLENGE_REJECT_PROTECTION_SPACE = 3
} tn_challenge_disposition;

/* NSURLSessionResponseDisposition (subset) */
typedef enum {
    TN_RESPONSE_CANCEL = 0,
    TN_RESPONSE_ALLOW = 1
} tn_response_disposition;

typedef enum { TN_TASK_DATA, TN_TASK_DOWNLOAD, TN_TASK_UPLOAD } tn_task_kind;

/* NSURLSessionTaskState */
typedef enum {
    TN_TASK_RUNNING = 0,
    TN_TASK_SUSPENDED = 1,
    TN_TASK_CANCELING = 2,
    TN_TASK_COMPLETED = 3
} tn_task_state;

/* ---- server trust: the S02 boundary ------------------------------------ */

/* One DER certificate. Leaf first. */
typedef struct {
    const uint8_t *der;
    size_t len;
} tn_cert;

/* Evaluates a server chain for SSL policy with `host` (SecPolicyCreateSSL +
 * SecTrustEvaluateWithError). Returns 1 trusted, 0 untrusted. Supplied by
 * S02; tests/trust_stub.c stands in for it. */
typedef int (*tn_trust_fn)(void *ctx, const tn_cert *chain, size_t count,
                           const char *host);

/* ---- requests and responses -------------------------------------------- */

typedef struct tn_request tn_request;
typedef struct tn_response tn_response;

tn_request *tn_request_create(const char *url);
tn_request *tn_request_copy(const tn_request *r);
void tn_request_free(tn_request *r);
int tn_request_set_method(tn_request *r, const char *method);
/* Replaces a header field (case-insensitive name); NULL value removes it. */
int tn_request_set_header(tn_request *r, const char *name, const char *value);
int tn_request_set_body(tn_request *r, const void *body, size_t len);
void tn_request_set_cache_policy(tn_request *r, tn_cache_policy p);
void tn_request_set_timeout(tn_request *r, double seconds);
const char *tn_request_url(const tn_request *r);
const char *tn_request_method(const tn_request *r);
const char *tn_request_header(const tn_request *r, const char *name);
size_t tn_request_body_len(const tn_request *r);

const char *tn_response_url(const tn_response *r);
int tn_response_status(const tn_response *r);
/* Last value of a header field, case-insensitive; NULL if absent. */
const char *tn_response_header(const tn_response *r, const char *name);
/* "HTTP/1.1" or "HTTP/2" (the ALPN result). */
const char *tn_response_protocol(const tn_response *r);
/* Content-Length, or -1 (NSURLResponseUnknownLength). */
int64_t tn_response_expected_length(const tn_response *r);
/* MIME type without parameters, lower-case; NULL if no Content-Type. */
const char *tn_response_mime_type(const tn_response *r);
/* 1 if the body came from the URL cache without a network fetch or after a
 * 304 revalidation. */
int tn_response_from_cache(const tn_response *r);

/* ---- cookie storage (NSHTTPCookieStorage) ------------------------------ */

typedef struct tn_cookie_store tn_cookie_store;

typedef struct {
    const char *name, *value, *domain, *path;
    int64_t expires; /* unix seconds; 0 for session cookies */
    int secure, http_only, host_only;
} tn_cookie_info;

tn_cookie_store *tn_cookie_store_create(void);
void tn_cookie_store_free(tn_cookie_store *s);
void tn_cookie_store_set_policy(tn_cookie_store *s, tn_cookie_policy p);
/* Stores one Set-Cookie field value received from `url`. `now` is unix time.
 * Returns 1 stored (or deleted an existing one by expiry), 0 rejected. */
int tn_cookie_store_set_from_header(tn_cookie_store *s, const char *url,
                                    const char *set_cookie, int64_t now);
/* Cookie request header for `url`, "" when none. Caller frees. */
char *tn_cookie_store_header_for_url(tn_cookie_store *s, const char *url,
                                     int64_t now);
size_t tn_cookie_store_count(tn_cookie_store *s, int64_t now);
/* Calls fn for every live cookie, sorted by domain, path, name. */
void tn_cookie_store_each(tn_cookie_store *s, int64_t now,
                          void (*fn)(void *ctx, const tn_cookie_info *c),
                          void *ctx);
void tn_cookie_store_clear(tn_cookie_store *s);

/* ---- URL cache (NSURLCache, memory only) ------------------------------- */

typedef struct tn_url_cache tn_url_cache;
tn_url_cache *tn_url_cache_create(size_t memory_capacity);
void tn_url_cache_free(tn_url_cache *c);
size_t tn_url_cache_usage(const tn_url_cache *c);
size_t tn_url_cache_count(const tn_url_cache *c);
void tn_url_cache_clear(tn_url_cache *c);

/* ---- sessions and tasks ----------------------------------------------- */

typedef struct tn_session tn_session;
typedef struct tn_task tn_task;

/* Every callback is optional. Missing ones take NSURLSession's default. */
typedef struct {
    /* willPerformHTTPRedirection: return the request to follow (the proposed
     * one, a modified copy or a new one) or NULL to stop and deliver the 3xx
     * response as the final one. Ownership of the return value passes to
     * the session; returning `proposed` is allowed. `proposed` stays owned
     * by the session unless it is returned, so never free it here. */
    tn_request *(*will_redirect)(void *ctx, tn_task *t, const tn_response *r,
                                 tn_request *proposed);
    /* didReceiveChallenge for NSURLAuthenticationMethodServerTrust.
     * `trusted` is the S02 evaluation result under default policy. */
    tn_challenge_disposition (*server_trust)(void *ctx, tn_task *t,
                                             const char *host, int trusted);
    tn_response_disposition (*did_receive_response)(void *ctx, tn_task *t,
                                                    const tn_response *r);
    void (*did_receive_data)(void *ctx, tn_task *t, const void *data,
                             size_t len);
    void (*did_send_body)(void *ctx, tn_task *t, int64_t sent,
                          int64_t total_sent, int64_t expected);
    void (*did_write_data)(void *ctx, tn_task *t, int64_t written,
                           int64_t total_written, int64_t expected);
    /* The file is removed when this returns, as on the Mac. */
    void (*did_finish_downloading)(void *ctx, tn_task *t, const char *path);
    /* error is TN_URL_OK or an NSURLErrorDomain code. */
    void (*did_complete)(void *ctx, tn_task *t, int error);
} tn_delegate;

typedef struct {
    tn_cookie_store *cookies;   /* NULL: no cookie handling */
    int should_set_cookies;     /* HTTPShouldSetCookies */
    tn_url_cache *cache;        /* NULL: no caching */
    tn_cache_policy cache_policy;
    double request_timeout;     /* seconds; 0 means 60 */
    int allow_http2;            /* offer h2 in ALPN */
    tn_trust_fn trust;          /* NULL: every server chain is untrusted */
    void *trust_ctx;
    const char *temp_dir;       /* download destination; NULL means $TMPDIR or /tmp */
    const char *user_agent;
    /* injectable clock for cookies and cache tests; NULL means time() */
    int64_t (*now)(void *ctx);
    void *now_ctx;
} tn_session_config;

void tn_session_config_default(tn_session_config *c);
tn_session *tn_session_create(const tn_session_config *c,
                              const tn_delegate *d, void *delegate_ctx);
/* Cancels remaining tasks (their did_complete fires with -999) and frees. */
void tn_session_invalidate_and_cancel(tn_session *s);

tn_task *tn_session_data_task(tn_session *s, const tn_request *r);
tn_task *tn_session_download_task(tn_session *s, const tn_request *r);
tn_task *tn_session_upload_task(tn_session *s, const tn_request *r,
                                const void *body, size_t len);

/* Tasks start suspended, as on the Mac. */
void tn_task_resume(tn_task *t);
void tn_task_cancel(tn_task *t);
tn_task_state tn_task_state_get(const tn_task *t);
unsigned tn_task_identifier(const tn_task *t);
tn_task_kind tn_task_kind_get(const tn_task *t);
const tn_request *tn_task_original_request(const tn_task *t);
const tn_request *tn_task_current_request(const tn_task *t);
const tn_response *tn_task_response(const tn_task *t);
int tn_task_error(const tn_task *t);
void tn_task_set_user(tn_task *t, void *user);
void *tn_task_user(const tn_task *t);

/* One turn of the session's run-loop source: moves transfers and delivers
 * delegate callbacks. Returns the number of tasks still running. */
int tn_session_step(tn_session *s, int timeout_ms);

/* Short description for an NSURLErrorDomain code. */
const char *tn_url_error_name(int code);

#ifdef __cplusplus
}
#endif
#endif
