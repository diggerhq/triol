#include "security.h"
#include <openssl/rand.h>
#include <openssl/x509v3.h>

int SecRandomCopyBytes(const void *source, size_t count, unsigned char *out) {
    if (source || !out || count > INT_MAX) return PARAM;
    return RAND_bytes(out, (int)count) == 1 ? OK : FAILURE;
}

X509 *certificate(const unsigned char *der, size_t n) {
    if (!der || !n || n > 65536) return NULL;
    const unsigned char *cursor = der;
    X509 *cert = d2i_X509(NULL, &cursor, (long)n);
    if (cursor != der + n) {
        X509_free(cert);
        return NULL;
    }
    return cert;
}

// No ambient roots or wall clock. Caller owns leaf and anchor store.
int evaluate(X509 *leaf, X509_STORE *anchors, time_t at) {
    if (!leaf || !anchors) return PARAM;
    X509_STORE_CTX *ctx = X509_STORE_CTX_new();
    int status = FAILURE;
    if (ctx && X509_STORE_CTX_init(ctx, anchors, leaf, NULL) == 1 &&
        X509_STORE_CTX_set_purpose(ctx, X509_PURPOSE_SSL_SERVER) == 1) {
        X509_STORE_CTX_set_time(ctx, 0, at);
        int result = X509_verify_cert(ctx);
        if (result == 1) status = OK;
        if (result == 0)
            status = X509_STORE_CTX_get_error(ctx) == X509_V_ERR_CERT_HAS_EXPIRED
                   ? EXPIRED : UNTRUSTED;
    }
    X509_STORE_CTX_free(ctx);
    return status;
}
