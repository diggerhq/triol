#include <CommonCrypto/CommonCrypto.h>
#include <CommonCrypto/CommonRandom.h>
#include <assert.h>
#include <stdio.h>
#include <openssl/evp.h>

static void digests(void) {
    unsigned char input[257], ref[64], out[64];
    memset(input, 'x', sizeof(input));
#define CHECK(alg, type, md) do {                                              \
    type c;                                                                    \
    unsigned len;                                                              \
    assert(EVP_Digest(input, sizeof(input), ref, &len, md(), NULL));            \
    assert(CC_##alg##_Init(&c));                                               \
    for (int i = 0; i < 257; i++) assert(CC_##alg##_Update(&c, input+i, 1));    \
    assert(CC_##alg##_Final(out, &c) && !memcmp(out, ref, len));                \
} while (0)
    CHECK(MD4, CC_MD4_CTX, EVP_md4);
    CHECK(MD5, CC_MD5_CTX, EVP_md5);
    CHECK(SHA1, CC_SHA1_CTX, EVP_sha1);
    CHECK(SHA224, CC_SHA256_CTX, EVP_sha224);
    CHECK(SHA256, CC_SHA256_CTX, EVP_sha256);
    CHECK(SHA384, CC_SHA512_CTX, EVP_sha384);
    CHECK(SHA512, CC_SHA512_CTX, EVP_sha512);
    const size_t lens[] = {20,16,32,48,64,28};
    for (unsigned a = 0; a < 6; a++) {
        CCHmacContext c;
        CCHmac(a, input, 200, input, 257, ref);
        CCHmacInit(&c, a, input, 200);
        CCHmacUpdate(&c, input, 127);
        CCHmacContext copy = c;
        CCHmacUpdate(&c, input + 127, 130);
        CCHmacFinal(&c, out);
        assert(!memcmp(ref, out, lens[a]));
        CCHmacUpdate(&copy, input + 127, 130);
        CCHmacFinal(&copy, out);
        assert(!memcmp(ref, out, lens[a]));
    }
}

static void roundtrip(CCAlgorithm alg, size_t k, CCOptions mode) {
    uint8_t key[32] = {1}, plain[33] = {42}, buf[64], ref[64];
    size_t n, last, total;
    CCCryptorRef c;
    CCOptions opt = mode | kCCOptionPKCS7Padding;
    assert(!CCCrypt(kCCEncrypt, alg, opt, key, k, NULL, plain, 33, ref, 64, &total));
    assert(!CCCryptorCreate(kCCEncrypt, alg, opt, key, k, NULL, &c));
    assert(CCCryptorGetOutputLength(c, 33, true) == total);
    assert(CCCryptorUpdate(c, plain, 33, buf, 1, &n) == kCCBufferTooSmall && !n);
    assert(!CCCryptorUpdate(c, plain, 33, buf, 64, &n));
    assert(CCCryptorFinal(c, buf+n, 0, &last) == kCCBufferTooSmall);
    assert(!CCCryptorFinal(c, buf+n, 64-n, &last));
    assert(n + last == total && !memcmp(buf, ref, total));
    if (!mode) {
        assert(!CCCryptorReset(c, NULL));
        assert(!CCCryptorUpdate(c, plain, 33, buf, 64, &n));
        assert(!CCCryptorFinal(c, buf+n, 64-n, &last));
        assert(n + last == total && !memcmp(buf, ref, total));
    }
    assert(!CCCryptorRelease(c));
    assert(!CCCrypt(kCCDecrypt, alg, opt, key, k, NULL, buf, total, buf, 33, &n));
    assert(n == 33 && !memcmp(buf, plain, n));
    assert(!CCCryptorCreate(kCCDecrypt, alg, opt, key, k, NULL, &c));
    n = 0;
    for (size_t i = 0; i < total; i++) {
        assert(!CCCryptorUpdate(c, ref+i, 1, buf+n, sizeof(buf)-n, &last));
        n += last;
    }
    assert(!CCCryptorFinal(c, buf+n, sizeof(buf)-n, &last));
    assert(n + last == 33 && !memcmp(buf, plain, 33));
    assert(!CCCryptorRelease(c));
}

int main(int argc, char **argv) {
    if (argc > 1) return CC_MD2_Init(NULL);
    digests();
    for (unsigned opt = 0; opt <= 2; opt += 2) {
        for (size_t k = 16; k <= 32; k += 8) roundtrip(kCCAlgorithmAES, k, opt);
        roundtrip(kCCAlgorithmDES, 8, opt);
        roundtrip(kCCAlgorithm3DES, 24, opt);
    }
    uint8_t a[64] = {0}, b[64];
    size_t n;
    assert(CCCrypt(0,0,0,a,16,NULL,a,1,b,64,&n) == kCCAlignmentError);
    assert(CCCrypt(0,0,0,a,15,NULL,a,16,b,64,&n) == kCCKeySizeError);
    assert(CCCrypt(0,0,1,a,16,NULL,a,16,b,15,&n) == kCCBufferTooSmall && n == 32);
    assert(!CCCrypt(0,0,1,a,16,NULL,a,16,b,64,&n));
    b[15] ^= 1; // deterministically invalidate the last padding byte
    assert(CCCrypt(1,0,1,a,16,NULL,b,32,b,64,&n) == kCCDecodeError);
    assert(CCKeyDerivationPBKDF(2,"x",1,a,4,1,0,b,20) == kCCParamError);
    assert(CCRandomGenerateBytes(NULL,1) == kCCParamError);
    assert(!CCRandomGenerateBytes(a,64) && !CCRandomGenerateBytes(b,64));
    assert(memcmp(a,b,64));
    puts("PASS streaming digests/HMAC, AES/DES/3DES, padding, retries, errors and RNG smoke");
    return 0;
}
