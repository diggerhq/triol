/* Test stand-in for the S02 trust boundary. */
#ifndef N07_TRUST_STUB_H
#define N07_TRUST_STUB_H

#include "tn_cfnetwork.h"

#include <stdlib.h>

typedef struct trust_stub trust_stub;
trust_stub *trust_stub_load(const char *anchors_pem);
void trust_stub_free(trust_stub *t);
/* tn_trust_fn: 1 when the chain reaches an anchor and names `host`. */
int trust_stub_evaluate(void *ctx, const tn_cert *chain, size_t n,
                        const char *host);

#endif
