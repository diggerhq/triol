#pragma once
#include <openssl/x509.h>
#include <time.h>

enum { OK = 0, PARAM = -50, DUPLICATE = -25299, MISSING = -25300,
       DENIED = -34018, FAILURE = -2070, EXPIRED = -67818, UNTRUSTED = -67843 };

int SecRandomCopyBytes(const void *source, size_t count, unsigned char *out);
X509 *certificate(const unsigned char *der, size_t n);
int evaluate(X509 *leaf, X509_STORE *anchors, time_t at);

// Trusted context supplied by the test harness, never by a query.
// dir is an open private directory. Each user has an independent random key.
struct session {
    int dir;
    unsigned char key[32], index_key[32];
    const char *group;
};
struct query {
    const char *group, *service, *account;
};
enum { MAX_VALUE = 4096 };
int item_add(const struct session *, struct query, const unsigned char *, size_t);
int item_copy(const struct session *, struct query, unsigned char out[MAX_VALUE], size_t *);
