/* U12-1 asset catalog payload codecs. Original code, Apache-2.0.
 *
 * Pure decoders, no global state, no allocation beyond per-call scratch.
 * Every decoder writes at most `cap` bytes to `dst`, returns TC_OK and the
 * decoded length in *out_len, or a named error and leaves *out_len at 0.
 * A decoder never returns partial data as success. */
#ifndef TIROL_ASSET_CODECS_H
#define TIROL_ASSET_CODECS_H

#include <stddef.h>
#include <stdint.h>

enum {
    TC_OK = 0,
    TC_ERR_ARG,           /* NULL pointer or impossible geometry */
    TC_ERR_TRUNCATED,     /* input ends before the stream does */
    TC_ERR_BAD_MAGIC,     /* unknown block or stream magic */
    TC_ERR_CORRUPT,       /* inconsistent header, table or bitstream */
    TC_ERR_BAD_DISTANCE,  /* match reaches before the start of output */
    TC_ERR_OVERFLOW,      /* output larger than cap */
    TC_ERR_SIZE_MISMATCH, /* block decoded to a size other than declared */
    TC_ERR_CHECKSUM,      /* zlib Adler-32 mismatch */
    TC_ERR_UNSUPPORTED,   /* valid but not implemented (LZFSE v1 block, zlib preset dict) */
    TC_ERR_NOMEM,
    TC_ERR_TRAILING,      /* bytes after the end of the stream */
};

const char *tc_strerror(int err);

/* LZFSE stream: blocks 'bvx2', 'bvxn', 'bvx-' ended by 'bvx$'.
 * Matches may reach back into earlier blocks. 'bvx1' is TC_ERR_UNSUPPORTED. */
int tc_lzfse_decode(const uint8_t *src, size_t n, uint8_t *dst, size_t cap, size_t *out_len);

/* Raw LZVN stream ended by the end-of-stream opcode. */
int tc_lzvn_decode(const uint8_t *src, size_t n, uint8_t *dst, size_t cap, size_t *out_len);

/* zlib (RFC 1950) wrapper with Adler-32, and raw deflate (RFC 1951). */
int tc_zlib_decode(const uint8_t *src, size_t n, uint8_t *dst, size_t cap, size_t *out_len);
int tc_inflate_raw(const uint8_t *src, size_t n, uint8_t *dst, size_t cap, size_t *out_len,
                   size_t *consumed);

/* Pixel formats, as the big-endian four-character code of the CSI header. */
#define TC_FCC(a, b, c, d) \
    (((uint32_t)(a) << 24) | ((uint32_t)(b) << 16) | ((uint32_t)(c) << 8) | (uint32_t)(d))
#define TC_PIX_GA8 TC_FCC('G', 'A', '8', ' ')
#define TC_PIX_GA16 TC_FCC('G', 'A', '1', '6')
#define TC_PIX_RGBW TC_FCC('R', 'G', 'B', 'W')

/* Bytes per pixel of a supported format, 0 if unsupported. */
unsigned tc_pixel_size(uint32_t fmt);

/* Convert w x h pixels (rows `bpr` bytes apart in `src`, `n` bytes total)
 * to tightly packed RGBA: 8 bits per channel, or 16 bits per channel as
 * native uint16_t. 8-bit channels widen by v*257, 16-bit narrow by
 * round(v*255/65535). Premultiplication is passed through unchanged. */
int tc_pixels_rgba8(uint32_t fmt, const uint8_t *src, size_t n, uint32_t w, uint32_t h,
                    size_t bpr, uint8_t *dst, size_t cap);
int tc_pixels_rgba16(uint32_t fmt, const uint8_t *src, size_t n, uint32_t w, uint32_t h,
                     size_t bpr, uint16_t *dst, size_t cap);

#endif
