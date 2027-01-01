#include "adapter.h"
#include <openssl/evp.h>
#include <openssl/hmac.h>
#include <openssl/md4.h>
#include <openssl/md5.h>
#include <openssl/rand.h>
#include <openssl/sha.h>

// Caller storage may have weaker alignment. Copy only the persistent prefix
// into a live, correctly aligned object. SHA-2/32 omits two derived fields.
#define FULL(s, alg) ((void)0)
#define RESTORE(s, alg) do { (s).num = ((s).Nl >> 3) % 64; (s).md_len = CC_##alg##_DIGEST_LENGTH; } while (0)
#define DIGEST(alg, cc, backend, restore)                                      \
    _Static_assert(sizeof(cc) <= sizeof(backend), "unexpected context size");  \
    int CC_##alg##_Init(cc *c) {                                              \
        backend s = {0};                                                      \
        if (!c || !alg##_Init(&s)) return 0;                                  \
        memcpy(c, &s, sizeof(*c));                                            \
        return 1;                                                             \
    }                                                                         \
    int CC_##alg##_Update(cc *c, const void *p, CC_LONG n) {                   \
        backend s;                                                            \
        if (!c || (!p && n)) return 0;                                        \
        memcpy(&s, c, sizeof(*c));                                            \
        restore(s, alg);                                                      \
        int ok = alg##_Update(&s, p, n);                                      \
        memcpy(c, &s, sizeof(*c));                                            \
        OPENSSL_cleanse(&s, sizeof(s));                                       \
        return ok;                                                            \
    }                                                                         \
    int CC_##alg##_Final(unsigned char *out, cc *c) {                          \
        backend s;                                                            \
        if (!c || !out) return 0;                                             \
        memcpy(&s, c, sizeof(*c));                                            \
        restore(s, alg);                                                      \
        int ok = alg##_Final(out, &s);                                        \
        OPENSSL_cleanse(c, sizeof(*c));                                       \
        OPENSSL_cleanse(&s, sizeof(s));                                       \
        return ok;                                                            \
    }                                                                         \
    unsigned char *CC_##alg(const void *p, CC_LONG n, unsigned char *out) {    \
        cc c;                                                                 \
        return CC_##alg##_Init(&c) && CC_##alg##_Update(&c, p, n) &&           \
               CC_##alg##_Final(out, &c) ? out : NULL;                         \
    }

_Static_assert(sizeof(CC_SHA256_CTX) == offsetof(SHA256_CTX, num), "SHA256 prefix");
_Static_assert(sizeof(CC_SHA512_CTX) == sizeof(SHA512_CTX), "SHA512 layout");
DIGEST(MD4, CC_MD4_CTX, MD4_CTX, FULL)
DIGEST(MD5, CC_MD5_CTX, MD5_CTX, FULL)
DIGEST(SHA1, CC_SHA1_CTX, SHA_CTX, FULL)
DIGEST(SHA224, CC_SHA256_CTX, SHA256_CTX, RESTORE)
DIGEST(SHA256, CC_SHA256_CTX, SHA256_CTX, RESTORE)
DIGEST(SHA384, CC_SHA512_CTX, SHA512_CTX, FULL)
DIGEST(SHA512, CC_SHA512_CTX, SHA512_CTX, FULL)

static const EVP_MD *digest(CCHmacAlgorithm alg) {
    switch (alg) {
    case kCCHmacAlgMD5: return EVP_md5();
    case kCCHmacAlgSHA1: return EVP_sha1();
    case kCCHmacAlgSHA224: return EVP_sha224();
    case kCCHmacAlgSHA256: return EVP_sha256();
    case kCCHmacAlgSHA384: return EVP_sha384();
    case kCCHmacAlgSHA512: return EVP_sha512();
    default: unsupported();
    }
}

void CCHmac(CCHmacAlgorithm alg, const void *key, size_t k, const void *p,
            size_t n, void *out) {
    if (!HMAC(digest(alg), key, k, p, n, out, NULL)) unsupported();
}

// HMAC_CTX exceeds the ABI's 384 bytes. Keep only RFC 2104's outer pad
// and the inline digest bytes. Recreate EVP metadata for each call. These
// six fixed digests have no pkey or heap state. Context copies are independent.
struct stream {
    CCHmacAlgorithm alg;
    uint8_t outer[128];
    uint8_t inner[EVP_MAX_MD_DATA_SIZE];
};
_Static_assert(sizeof(struct stream) <= sizeof(CCHmacContext), "HMAC storage");

void CCHmacInit(CCHmacContext *c, CCHmacAlgorithm alg, const void *key, size_t k) {
    const EVP_MD *md = digest(alg);
    size_t b = EVP_MD_block_size(md);
    struct stream s = {.alg = alg};
    uint8_t pad[128] = {0};
    if (b > sizeof(pad)) unsupported();
    if (k > b) {
        if (!EVP_Digest(key, k, pad, NULL, md, NULL)) unsupported();
    } else if (k) memcpy(pad, key, k);
    for (size_t i = 0; i < b; i++) {
        s.outer[i] = pad[i] ^ 0x5c;
        pad[i] ^= 0x36;
    }
    EVP_MD_CTX ctx = {0};
    if (!EVP_DigestInit(&ctx, md) || !EVP_DigestUpdate(&ctx, pad, b)) unsupported();
    memcpy(s.inner, ctx.md_data, sizeof(s.inner));
    memcpy(c, &s, sizeof(s));
    OPENSSL_cleanse(&ctx, sizeof(ctx));
    OPENSSL_cleanse(pad, sizeof(pad));
    OPENSSL_cleanse(&s, sizeof(s));
}

static void step(CCHmacContext *c, const void *p, size_t n, void *out) {
    struct stream s;
    memcpy(&s, c, sizeof(s));
    const EVP_MD *md = digest(s.alg);
    EVP_MD_CTX ctx = {0};
    if (!EVP_DigestInit(&ctx, md)) unsupported();
    memcpy(ctx.md_data, s.inner, sizeof(s.inner));
    if (!EVP_DigestUpdate(&ctx, p, n)) unsupported();
    if (out) {
        uint8_t inner[EVP_MAX_MD_SIZE];
        unsigned len;
        if (!EVP_DigestFinal_ex(&ctx, inner, &len) || !EVP_DigestInit(&ctx, md) ||
            !EVP_DigestUpdate(&ctx, s.outer, EVP_MD_block_size(md)) ||
            !EVP_DigestUpdate(&ctx, inner, len) || !EVP_DigestFinal_ex(&ctx, out, NULL))
            unsupported();
        OPENSSL_cleanse(inner, sizeof(inner));
        OPENSSL_cleanse(c, sizeof(*c));
    } else {
        memcpy(s.inner, ctx.md_data, sizeof(s.inner));
        memcpy(c, &s, sizeof(s));
    }
    OPENSSL_cleanse(&ctx, sizeof(ctx));
    OPENSSL_cleanse(&s, sizeof(s));
}
void CCHmacUpdate(CCHmacContext *c, const void *p, size_t n) { step(c,p,n,NULL); }
void CCHmacFinal(CCHmacContext *c, void *out) { step(c,NULL,0,out); }

int CCKeyDerivationPBKDF(CCPBKDFAlgorithm a, const char *pw, size_t n,
                         const uint8_t *salt, size_t k, CCPseudoRandomAlgorithm prf,
                         unsigned rounds, uint8_t *out, size_t len) {
    static const CCHmacAlgorithm map[] = {0, kCCHmacAlgSHA1, kCCHmacAlgSHA224,
        kCCHmacAlgSHA256, kCCHmacAlgSHA384, kCCHmacAlgSHA512};
    if (a != kCCPBKDF2 || !prf || prf > 5 || !rounds || (!pw && n) ||
        (!salt && k) || !out || !len) return kCCParamError;
    const EVP_MD *md = digest(map[prf]);
    if ((len - 1) / EVP_MD_size(md) >= UINT32_MAX) return kCCOverflow;
    return PKCS5_PBKDF2_HMAC(pw, n, salt, k, rounds, md, len, out)
        ? kCCSuccess : kCCUnspecifiedError;
}

CCRNGStatus CCRandomGenerateBytes(void *p, size_t n) {
    if (!n) return kCCSuccess;
    if (!p) return kCCParamError;
    return RAND_bytes(p, n) ? kCCSuccess : kCCRNGFailure;
}
