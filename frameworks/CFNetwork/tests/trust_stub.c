/* Test stand-in for the S02 trust boundary (SecPolicyCreateSSL +
 * SecTrustEvaluateWithError with explicit anchors). Original Tirol test
 * code (Apache-2.0). Uses OpenSSL directly; never linked into a guest. */
#include "trust_stub.h"

#include <openssl/pem.h>
#include <openssl/x509.h>
#include <openssl/x509v3.h>

#include <stdio.h>

struct trust_stub {
    X509_STORE *store;
};

trust_stub *trust_stub_load(const char *anchors_pem)
{
    trust_stub *t = calloc(1, sizeof *t);
    if (!t)
        return NULL;
    t->store = X509_STORE_new();
    if (!t->store || X509_STORE_load_file(t->store, anchors_pem) != 1) {
        trust_stub_free(t);
        return NULL;
    }
    return t;
}

void trust_stub_free(trust_stub *t)
{
    if (!t)
        return;
    X509_STORE_free(t->store);
    free(t);
}

int trust_stub_evaluate(void *ctx, const tn_cert *chain, size_t n,
                        const char *host)
{
    trust_stub *t = ctx;
    int ok = 0;
    X509 *leaf = NULL;
    STACK_OF(X509) *rest = sk_X509_new_null();
    X509_STORE_CTX *x = X509_STORE_CTX_new();
    if (!rest || !x || !n)
        goto out;
    for (size_t i = 0; i < n; i++) {
        const unsigned char *p = chain[i].der;
        X509 *c = d2i_X509(NULL, &p, (long)chain[i].len);
        if (!c)
            goto out;
        if (!i)
            leaf = c;
        else if (!sk_X509_push(rest, c)) {
            X509_free(c);
            goto out;
        }
    }
    if (X509_STORE_CTX_init(x, t->store, leaf, rest) != 1)
        goto out;
    X509_STORE_CTX_set_purpose(x, X509_PURPOSE_SSL_SERVER);
    if (X509_verify_cert(x) != 1)
        goto out;
    ok = X509_check_host(leaf, host, 0, 0, NULL) == 1 ||
         X509_check_ip_asc(leaf, host, 0) == 1;
out:
    X509_STORE_CTX_free(x);
    sk_X509_pop_free(rest, X509_free);
    X509_free(leaf);
    return ok;
}
