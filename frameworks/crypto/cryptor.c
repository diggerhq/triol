#include "adapter.h"
#include <openssl/cipher.h>

struct _CCCryptor {
    EVP_CIPHER_CTX ctx;
    CCMode mode;
    size_t block, partial;
    bool done;
};

static const EVP_CIPHER *select_cipher(CCAlgorithm a, CCMode mode, size_t n) {
    bool ecb = mode == kCCModeECB;
    if (mode == kCCModeCTR && a != kCCAlgorithmAES) unsupported();
    switch (a) {
    case kCCAlgorithmDES: return n != 8 ? NULL : ecb ? EVP_des_ecb() : EVP_des_cbc();
    case kCCAlgorithm3DES: return n != 24 ? NULL : ecb ? EVP_des_ede3() : EVP_des_ede3_cbc();
    case kCCAlgorithmAES:
#define AES(bits) case bits / 8: return ecb ? EVP_aes_##bits##_ecb() : \
    mode == kCCModeCTR ? EVP_aes_##bits##_ctr() : EVP_aes_##bits##_cbc()
        switch (n) {
        AES(128);
        AES(192);
        AES(256);
        default: return NULL;
        }
#undef AES
    default: unsupported();
    }
}

CCCryptorStatus CCCryptorRelease(CCCryptorRef c) {
    if (!c) return kCCParamError;
    EVP_CIPHER_CTX_cleanup(&c->ctx);
    OPENSSL_cleanse(c, sizeof(*c));
    free(c);
    return kCCSuccess;
}

static const uint8_t zero_iv[16];

CCCryptorStatus CCCryptorCreateWithMode(CCOperation op, CCMode mode, CCAlgorithm a,
        CCPadding pad, const void *iv, const void *key, size_t n, const void *tweak,
        size_t tweak_len, int rounds, CCModeOptions flags, CCCryptorRef *out) {
    if (!out || !key || op > kCCDecrypt || pad > ccPKCS7Padding) return kCCParamError;
    if (mode != kCCModeECB && mode != kCCModeCBC && mode != kCCModeCTR) unsupported();
    if (tweak || tweak_len || rounds) unsupported();
    if (mode == kCCModeCTR ? flags != kCCModeOptionCTR_BE || pad : flags != 0)
        return kCCParamError;
    const EVP_CIPHER *cipher = select_cipher(a, mode, n);
    if (!cipher) return kCCKeySizeError;
    CCCryptorRef c = calloc(1, sizeof(*c));
    if (!c) return kCCMemoryFailure;
    c->mode = mode;
    c->block = EVP_CIPHER_block_size(cipher);
    EVP_CIPHER_CTX_init(&c->ctx);
    if (!EVP_CipherInit_ex(&c->ctx, cipher, NULL, key, iv ? iv : zero_iv, op == kCCEncrypt) ||
        !EVP_CIPHER_CTX_set_padding(&c->ctx, pad)) {
        CCCryptorRelease(c);
        return kCCUnspecifiedError;
    }
    *out = c;
    return kCCSuccess;
}

CCCryptorStatus CCCryptorCreate(CCOperation op, CCAlgorithm a, CCOptions opt,
        const void *key, size_t n, const void *iv, CCCryptorRef *out) {
    if (opt & ~(kCCOptionPKCS7Padding | kCCOptionECBMode)) return kCCParamError;
    CCMode mode = opt & kCCOptionECBMode ? kCCModeECB : kCCModeCBC;
    return CCCryptorCreateWithMode(op, mode, a, opt & kCCOptionPKCS7Padding,
                                  iv, key, n, NULL, 0, 0, 0, out);
}

CCCryptorStatus CCCryptorReset(CCCryptorRef c, const void *iv) {
    if (!c) return kCCParamError;
    if (c->mode == kCCModeECB) return kCCUnimplemented;
    if (!EVP_CipherInit_ex(&c->ctx, NULL, NULL, NULL, iv ? iv : zero_iv, -1))
        return kCCUnspecifiedError;
    c->partial = 0;
    c->done = false;
    return kCCSuccess;
}

size_t CCCryptorGetOutputLength(CCCryptorRef c, size_t n, bool final) {
    if (!c || c->done || n > SIZE_MAX - 2 * c->block) return 0;
    size_t count = EVP_CIPHER_CTX_max_next_update(&c->ctx, n);
    if (final && c->block > 1 && !(c->ctx.flags & EVP_CIPH_NO_PADDING) &&
        (c->ctx.encrypt || (!n && c->ctx.final_used) ||
         (n && (n + c->partial) % c->block == 0))) count += c->block;
    return count;
}

CCCryptorStatus CCCryptorUpdate(CCCryptorRef c, const void *in, size_t n,
        void *out, size_t cap, size_t *moved) {
    if (!c || !moved || (!in && n)) return kCCParamError;
    *moved = 0;
    if (c->done) return kCCCallSequenceError;
    if (!n) return kCCSuccess;
    if (n > SIZE_MAX - 2 * c->block) return kCCOverflow;
    size_t need = CCCryptorGetOutputLength(c, n, false);
    if (need > cap) return kCCBufferTooSmall;
    if (need && !out) return kCCParamError;
    // EVP may flush an earlier block before consuming the current input.
    void *copy = NULL;
    if (in == out) {
        copy = OPENSSL_memdup(in, n);
        if (!copy) return kCCMemoryFailure;
        in = copy;
    }
    uint8_t scratch[16];
    int ok = EVP_CipherUpdate_ex(&c->ctx, need ? out : scratch, moved, need, in, n);
    OPENSSL_clear_free(copy, n);
    if (!ok) return kCCUnspecifiedError;
    c->partial = (c->partial + n) % c->block;
    return kCCSuccess;
}

CCCryptorStatus CCCryptorFinal(CCCryptorRef c, void *out, size_t cap, size_t *moved) {
    if (!c || !moved) return kCCParamError;
    *moved = 0;
    if (c->done) return kCCCallSequenceError;
    if (c->partial && (!c->ctx.encrypt || (c->ctx.flags & EVP_CIPH_NO_PADDING))) return kCCAlignmentError;
    // Finalize a copy so a short buffer leaves the original state retryable.
    EVP_CIPHER_CTX trial;
    EVP_CIPHER_CTX_init(&trial);
    if (!EVP_CIPHER_CTX_copy(&trial, &c->ctx)) return kCCMemoryFailure;
    uint8_t buf[16];
    size_t len;
    int ok = EVP_CipherFinal_ex2(&trial, buf, &len, sizeof(buf));
    EVP_CIPHER_CTX_cleanup(&trial);
    CCStatus st = kCCSuccess;
    if (!ok) st = kCCDecodeError;
    else if (len > cap) st = kCCBufferTooSmall;
    else if (len && !out) st = kCCParamError;
    else {
        if (len) memcpy(out, buf, len);
        *moved = len;
        c->done = true;
    }
    OPENSSL_cleanse(buf, sizeof(buf));
    return st;
}

CCCryptorStatus CCCrypt(CCOperation op, CCAlgorithm a, CCOptions opt, const void *key,
        size_t k, const void *iv, const void *in, size_t n, void *out, size_t cap, size_t *moved) {
    if (!moved || (!in && n)) return kCCParamError;
    *moved = 0;
    CCCryptorRef c;
    CCStatus st = CCCryptorCreate(op, a, opt, key, k, iv, &c);
    if (st) return st;
    size_t first, last;
    st = CCCryptorUpdate(c, in, n, out, cap, &first);
    if (!st) st = CCCryptorFinal(c, out ? (uint8_t *)out + first : NULL, cap - first, &last);
    if (!st) *moved = first + last;
    if (st == kCCBufferTooSmall) *moved = first + CCCryptorGetOutputLength(c, first ? 0 : n, true);
    CCCryptorRelease(c);
    return st;
}
