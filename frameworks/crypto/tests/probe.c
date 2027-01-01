// Same caller for a native Mac capture and a portable host test.
// Write raw bytes in vectors.json order, with no host formatting.
#include <CommonCrypto/CommonCrypto.h>
#include <CommonCrypto/CommonRandom.h>
#include <unistd.h>

static const uint8_t key[] = {0x2b,0x7e,0x15,0x16,0x28,0xae,0xd2,0xa6,
                              0xab,0xf7,0x15,0x88,0x09,0xcf,0x4f,0x3c};
static const uint8_t plain[] = {
    0x6b,0xc1,0xbe,0xe2,0x2e,0x40,0x9f,0x96,0xe9,0x3d,0x7e,0x11,0x73,0x93,0x17,0x2a,
    0xae,0x2d,0x8a,0x57,0x1e,0x03,0xac,0x9c,0x9e,0xb7,0x6f,0xac,0x45,0xaf,0x8e,0x51
};

int main(void) {
    uint8_t out[148], iv[16], hkey[20];
    size_t n;
    for (int i = 0; i < 20; i++) hkey[i] = 0x0b;
    if (!CC_SHA256("abc", 3, out)) return 1;
    CCHmac(kCCHmacAlgSHA256, hkey, 20, "Hi There", 8, out + 32);
    if (CCKeyDerivationPBKDF(kCCPBKDF2, "password", 8, (const uint8_t *)"salt", 4,
                             kCCPRFHmacAlgSHA1, 2, out + 64, 20)) return 2;
    for (int i = 0; i < 16; i++) iv[i] = i;
    if (CCCrypt(kCCEncrypt, kCCAlgorithmAES, 0, key, 16, iv, plain, 32,
                out + 84, 32, &n) || n != 32) return 3;
    for (int i = 0; i < 16; i++) iv[i] = 240 + i;
    CCCryptorRef c;
    if (CCCryptorCreateWithMode(kCCEncrypt, kCCModeCTR, kCCAlgorithmAES, ccNoPadding,
            iv, key, 16, NULL, 0, 0, kCCModeOptionCTR_BE, &c)) return 4;
    if (CCCryptorUpdate(c, plain, 32, out + 116, 32, &n) || n != 32) return 5;
    if (CCCryptorRelease(c)) return 6;
    return write(1, out, sizeof(out)) == sizeof(out) ? 0 : 7;
}
