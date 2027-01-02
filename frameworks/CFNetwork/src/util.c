/* N07 helpers: strings, headers, URLs, requests, responses, error mapping.
 * Original Tirol code (Apache-2.0). */
#include "internal.h"

#include <curl/curl.h>

#include <ctype.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

char *tn_strdup(const char *s)
{
    return s ? tn_strndup(s, strlen(s)) : NULL;
}

char *tn_strndup(const char *s, size_t n)
{
    char *p = malloc(n + 1);
    if (!p)
        return NULL;
    memcpy(p, s, n);
    p[n] = 0;
    return p;
}

int tn_strcaseeq(const char *a, const char *b)
{
    for (; *a && *b; a++, b++)
        if (tolower((unsigned char)*a) != tolower((unsigned char)*b))
            return 0;
    return *a == *b;
}

int tn_strncaseeq(const char *a, const char *b, size_t n)
{
    for (size_t i = 0; i < n; i++) {
        if (tolower((unsigned char)a[i]) != tolower((unsigned char)b[i]))
            return 0;
        if (!a[i])
            return 1;
    }
    return 1;
}

void tn_lower(char *s)
{
    for (; s && *s; s++)
        *s = (char)tolower((unsigned char)*s);
}

/* ---- headers ----------------------------------------------------------- */

void tn_headers_init(tn_headers *h)
{
    memset(h, 0, sizeof *h);
}

void tn_headers_clear(tn_headers *h)
{
    for (size_t i = 0; i < h->n; i++) {
        free(h->name[i]);
        free(h->value[i]);
    }
    h->n = 0;
}

int tn_headers_add(tn_headers *h, const char *name, const char *value)
{
    if (h->n >= TN_MAX_HEADERS || strlen(name) > TN_MAX_FIELD ||
        strlen(value) > TN_MAX_FIELD)
        return -1;
    char *n = tn_strdup(name), *v = tn_strdup(value);
    if (!n || !v) {
        free(n);
        free(v);
        return -1;
    }
    h->name[h->n] = n;
    h->value[h->n] = v;
    h->n++;
    return 0;
}

int tn_headers_set(tn_headers *h, const char *name, const char *value)
{
    size_t j = 0;
    for (size_t i = 0; i < h->n; i++) {
        if (tn_strcaseeq(h->name[i], name)) {
            free(h->name[i]);
            free(h->value[i]);
            continue;
        }
        h->name[j] = h->name[i];
        h->value[j] = h->value[i];
        j++;
    }
    h->n = j;
    return value ? tn_headers_add(h, name, value) : 0;
}

const char *tn_headers_get(const tn_headers *h, const char *name)
{
    const char *found = NULL;
    for (size_t i = 0; i < h->n; i++)
        if (tn_strcaseeq(h->name[i], name))
            found = h->value[i];
    return found;
}

int tn_headers_copy(tn_headers *dst, const tn_headers *src)
{
    tn_headers_init(dst);
    for (size_t i = 0; i < src->n; i++)
        if (tn_headers_add(dst, src->name[i], src->value[i]) < 0) {
            tn_headers_clear(dst);
            return -1;
        }
    return 0;
}

/* ---- URLs ---------------------------------------------------------------- */

int tn_url_parse(const char *url, tn_url *out)
{
    memset(out, 0, sizeof *out);
    CURLU *u = curl_url();
    if (!u)
        return -1;
    int rc = -1;
    char *port = NULL;
    if (curl_url_set(u, CURLUPART_URL, url, 0) != CURLUE_OK)
        goto done;
    if (curl_url_get(u, CURLUPART_SCHEME, &out->scheme, 0) != CURLUE_OK ||
        curl_url_get(u, CURLUPART_HOST, &out->host, 0) != CURLUE_OK ||
        curl_url_get(u, CURLUPART_PATH, &out->path, 0) != CURLUE_OK ||
        curl_url_get(u, CURLUPART_PORT, &port, CURLU_DEFAULT_PORT) != CURLUE_OK)
        goto done;
    out->port = strtol(port, NULL, 10);
    tn_lower(out->host);
    rc = 0;
done:
    curl_free(port);
    curl_url_cleanup(u);
    if (rc)
        tn_url_free(out);
    return rc;
}

void tn_url_free(tn_url *u)
{
    curl_free(u->scheme);
    curl_free(u->host);
    curl_free(u->path);
    memset(u, 0, sizeof *u);
}

char *tn_url_resolve(const char *base, const char *ref)
{
    CURLU *u = curl_url();
    char *out = NULL, *copy = NULL;
    if (u && curl_url_set(u, CURLUPART_URL, base, 0) == CURLUE_OK &&
        curl_url_set(u, CURLUPART_URL, ref, 0) == CURLUE_OK &&
        curl_url_get(u, CURLUPART_URL, &out, 0) == CURLUE_OK)
        copy = tn_strdup(out);
    curl_free(out);
    curl_url_cleanup(u);
    return copy;
}

int tn_host_is_ip(const char *host)
{
    if (strchr(host, ':') || host[0] == '[')
        return 1;
    for (const char *p = host; *p; p++)
        if (!isdigit((unsigned char)*p) && *p != '.')
            return 0;
    return 1;
}

/* ---- requests -------------------------------------------------------------- */

tn_request *tn_request_create(const char *url)
{
    if (!url)
        return NULL;
    tn_request *r = calloc(1, sizeof *r);
    if (!r)
        return NULL;
    r->url = tn_strdup(url);
    r->method = tn_strdup("GET");
    tn_headers_init(&r->headers);
    r->timeout = 60;
    if (!r->url || !r->method) {
        tn_request_free(r);
        return NULL;
    }
    return r;
}

tn_request *tn_request_copy(const tn_request *src)
{
    tn_request *r = tn_request_create(src->url);
    if (!r)
        return NULL;
    if (tn_request_set_method(r, src->method) ||
        tn_headers_copy(&r->headers, &src->headers) ||
        tn_request_set_body(r, src->body, src->body_len)) {
        tn_request_free(r);
        return NULL;
    }
    r->cache_policy = src->cache_policy;
    r->cache_policy_set = src->cache_policy_set;
    r->timeout = src->timeout;
    return r;
}

void tn_request_free(tn_request *r)
{
    if (!r)
        return;
    free(r->url);
    free(r->method);
    tn_headers_clear(&r->headers);
    free(r->body);
    free(r);
}

int tn_request_set_method(tn_request *r, const char *method)
{
    if (!method || !*method)
        return -1;
    char *m = tn_strdup(method);
    if (!m)
        return -1;
    free(r->method);
    r->method = m;
    return 0;
}

int tn_request_set_header(tn_request *r, const char *name, const char *value)
{
    return tn_headers_set(&r->headers, name, value);
}

int tn_request_set_body(tn_request *r, const void *body, size_t len)
{
    free(r->body);
    r->body = NULL;
    r->body_len = 0;
    if (!body || !len)
        return 0;
    r->body = malloc(len);
    if (!r->body)
        return -1;
    memcpy(r->body, body, len);
    r->body_len = len;
    return 0;
}

void tn_request_set_cache_policy(tn_request *r, tn_cache_policy p)
{
    r->cache_policy = p;
    r->cache_policy_set = 1;
}

void tn_request_set_timeout(tn_request *r, double seconds)
{
    r->timeout = seconds;
}

const char *tn_request_url(const tn_request *r) { return r->url; }
const char *tn_request_method(const tn_request *r) { return r->method; }
size_t tn_request_body_len(const tn_request *r) { return r->body_len; }

const char *tn_request_header(const tn_request *r, const char *name)
{
    return tn_headers_get(&r->headers, name);
}

/* ---- responses ------------------------------------------------------------ */

tn_response *tn_response_new(const char *url, int status, const char *proto,
                             const tn_headers *h)
{
    tn_response *r = calloc(1, sizeof *r);
    if (!r)
        return NULL;
    r->url = tn_strdup(url);
    r->status = status;
    snprintf(r->protocol, sizeof r->protocol, "%s", proto);
    if (!r->url || tn_headers_copy(&r->headers, h)) {
        free(r->url);
        free(r);
        return NULL;
    }
    const char *ct = tn_headers_get(&r->headers, "Content-Type");
    if (ct) {
        size_t n = strcspn(ct, ";");
        while (n && (ct[n - 1] == ' ' || ct[n - 1] == '\t'))
            n--;
        r->mime = tn_strndup(ct, n);
        tn_lower(r->mime);
    }
    return r;
}

tn_response *tn_response_clone(const tn_response *src)
{
    tn_response *r = tn_response_new(src->url, src->status, src->protocol,
                                     &src->headers);
    if (r)
        r->from_cache = src->from_cache;
    return r;
}

void tn_response_free(tn_response *r)
{
    if (!r)
        return;
    free(r->url);
    free(r->mime);
    tn_headers_clear(&r->headers);
    free(r);
}

const char *tn_response_url(const tn_response *r) { return r->url; }
int tn_response_status(const tn_response *r) { return r->status; }
const char *tn_response_protocol(const tn_response *r) { return r->protocol; }
const char *tn_response_mime_type(const tn_response *r) { return r->mime; }
int tn_response_from_cache(const tn_response *r) { return r->from_cache; }

const char *tn_response_header(const tn_response *r, const char *name)
{
    return tn_headers_get(&r->headers, name);
}

int64_t tn_response_expected_length(const tn_response *r)
{
    const char *v = tn_headers_get(&r->headers, "Content-Length");
    if (!v || !*v)
        return -1;
    char *end;
    long long n = strtoll(v, &end, 10);
    return (*end || n < 0) ? -1 : n;
}

/* ---- errors ------------------------------------------------------------- */

int tn_map_curl_error(int code)
{
    switch ((CURLcode)code) {
    case CURLE_OK:
        return TN_URL_OK;
    case CURLE_UNSUPPORTED_PROTOCOL:
        return TN_URL_ERR_UNSUPPORTED_URL;
    case CURLE_URL_MALFORMAT:
        return TN_URL_ERR_BAD_URL;
    case CURLE_COULDNT_RESOLVE_HOST:
        return TN_URL_ERR_CANNOT_FIND_HOST;
    case CURLE_COULDNT_CONNECT:
        return TN_URL_ERR_CANNOT_CONNECT_TO_HOST;
    case CURLE_OPERATION_TIMEDOUT:
        return TN_URL_ERR_TIMED_OUT;
    case CURLE_GOT_NOTHING:
    case CURLE_RECV_ERROR:
    case CURLE_SEND_ERROR:
    case CURLE_PARTIAL_FILE:
    case CURLE_HTTP2_STREAM:
        return TN_URL_ERR_NETWORK_CONNECTION_LOST;
    case CURLE_WEIRD_SERVER_REPLY:
    case CURLE_HTTP2:
    case CURLE_BAD_CONTENT_ENCODING:
        return TN_URL_ERR_BAD_SERVER_RESPONSE;
    case CURLE_PEER_FAILED_VERIFICATION:
        return TN_URL_ERR_SERVER_CERTIFICATE_UNTRUSTED;
    case CURLE_SSL_CONNECT_ERROR:
    case CURLE_SSL_CERTPROBLEM:
    case CURLE_SSL_CIPHER:
        return TN_URL_ERR_SECURE_CONNECTION_FAILED;
    case CURLE_WRITE_ERROR:
        return TN_URL_ERR_CANNOT_WRITE_TO_FILE;
    case CURLE_ABORTED_BY_CALLBACK:
        return TN_URL_ERR_CANCELLED;
    default:
        return TN_URL_ERR_UNKNOWN;
    }
}

const char *tn_url_error_name(int code)
{
    switch (code) {
    case TN_URL_OK: return "ok";
    case TN_URL_ERR_CANCELLED: return "NSURLErrorCancelled";
    case TN_URL_ERR_BAD_URL: return "NSURLErrorBadURL";
    case TN_URL_ERR_TIMED_OUT: return "NSURLErrorTimedOut";
    case TN_URL_ERR_UNSUPPORTED_URL: return "NSURLErrorUnsupportedURL";
    case TN_URL_ERR_CANNOT_FIND_HOST: return "NSURLErrorCannotFindHost";
    case TN_URL_ERR_CANNOT_CONNECT_TO_HOST: return "NSURLErrorCannotConnectToHost";
    case TN_URL_ERR_NETWORK_CONNECTION_LOST: return "NSURLErrorNetworkConnectionLost";
    case TN_URL_ERR_HTTP_TOO_MANY_REDIRECTS: return "NSURLErrorHTTPTooManyRedirects";
    case TN_URL_ERR_RESOURCE_UNAVAILABLE: return "NSURLErrorResourceUnavailable";
    case TN_URL_ERR_BAD_SERVER_RESPONSE: return "NSURLErrorBadServerResponse";
    case TN_URL_ERR_CANNOT_WRITE_TO_FILE: return "NSURLErrorCannotWriteToFile";
    case TN_URL_ERR_SECURE_CONNECTION_FAILED: return "NSURLErrorSecureConnectionFailed";
    case TN_URL_ERR_SERVER_CERTIFICATE_UNTRUSTED: return "NSURLErrorServerCertificateUntrusted";
    default: return "NSURLErrorUnknown";
    }
}
