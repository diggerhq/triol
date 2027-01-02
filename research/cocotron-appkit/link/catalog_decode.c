// The CoreUI catalog reader requests only LZFSE. Other algorithms fail.
#include <lzfse.h>
#ifdef CATALOG_HOST_TEST
#include <string.h>
typedef enum { COMPRESSION_LZFSE = 0x801 } compression_algorithm;
#else
#include <compression.h>
#endif

size_t compression_decode_buffer(uint8_t *dst, size_t capacity,
                                 const uint8_t *src, size_t length,
                                 void *scratch, compression_algorithm algorithm) {
    if (algorithm != COMPRESSION_LZFSE || !length || !capacity)
        return 0;
    return lzfse_decode_buffer(dst, capacity, src, length, scratch);
}

#ifdef CATALOG_HOST_TEST
int main(void) {
    uint8_t pixels[16384], encoded[sizeof pixels], decoded[sizeof pixels];
    for (size_t i = 0; i < sizeof pixels; ++i)
        pixels[i] = (uint8_t)((i / 64) ^ (i % 8));
    size_t n = lzfse_encode_buffer(encoded, sizeof encoded, pixels, sizeof pixels, NULL);
    if (!n || n >= sizeof pixels)
        return 1;
    if (compression_decode_buffer(decoded, sizeof decoded, encoded, n, NULL,
                                  COMPRESSION_LZFSE) != sizeof pixels ||
        memcmp(decoded, pixels, sizeof pixels))
        return 2;
    if (compression_decode_buffer(decoded, sizeof decoded, encoded, n, NULL, 0))
        return 3;
    encoded[0] ^= 0xff;
    return compression_decode_buffer(decoded, sizeof decoded, encoded, n, NULL,
                                     COMPRESSION_LZFSE) ? 4 : 0;
}
#endif
