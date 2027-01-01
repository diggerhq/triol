#include "adapter.h"

// Public symbols outside the profile. Never return success from a placeholder.
int CC_MD2_Init(CC_MD2_CTX *c) { unsupported(); }
int CC_MD2_Update(CC_MD2_CTX *c, const void *p, CC_LONG n) { unsupported(); }
int CC_MD2_Final(unsigned char *out, CC_MD2_CTX *c) { unsupported(); }
unsigned char *CC_MD2(const void *p, CC_LONG n, unsigned char *out) { unsupported(); }
unsigned CCCalibratePBKDF(CCPBKDFAlgorithm a, size_t p, size_t s,
                          CCPseudoRandomAlgorithm prf, size_t k, uint32_t ms) { unsupported(); }
CCCryptorStatus CCCryptorCreateFromData(CCOperation op, CCAlgorithm alg, CCOptions opt,
        const void *key, size_t k, const void *iv, const void *data, size_t n,
        CCCryptorRef *out, size_t *used) { unsupported(); }

static const uint8_t initial[8] = {0xa6,0xa6,0xa6,0xa6,0xa6,0xa6,0xa6,0xa6};
const uint8_t *const CCrfc3394_iv = initial;
const size_t CCrfc3394_ivLen = sizeof(initial);
int CCSymmetricKeyWrap(CCWrappingAlgorithm a, const uint8_t *iv, size_t i,
        const uint8_t *key, size_t k, const uint8_t *p, size_t n,
        uint8_t *out, size_t *len) { unsupported(); }
int CCSymmetricKeyUnwrap(CCWrappingAlgorithm a, const uint8_t *iv, size_t i,
        const uint8_t *key, size_t k, const uint8_t *p, size_t n,
        uint8_t *out, size_t *len) { unsupported(); }
size_t CCSymmetricWrappedSize(CCWrappingAlgorithm a, size_t n) { unsupported(); }
size_t CCSymmetricUnwrappedSize(CCWrappingAlgorithm a, size_t n) { unsupported(); }
