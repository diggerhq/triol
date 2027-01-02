/* Tirol ImageIO internals (Q04). Original code. */
#ifndef TIROL_IIO_INTERNAL_H
#define TIROL_IIO_INTERNAL_H
#include <ImageIO/ImageIO.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/* Input bytes as the source currently holds them. `final` is false while an
 * incremental source may still receive more data. */
typedef struct { const uint8_t *p; size_t n; bool final; } iio_in;

typedef enum {
  IIO_OK = 0,
  IIO_NEED_MORE,   /* the bytes end before the structure does */
  IIO_INVALID,     /* the bytes contradict the format */
  IIO_UNSUPPORTED, /* valid, but a variant Tirol does not decode (reported as T0 UNSUPPORTED) */
  IIO_NOMEM
} iio_rc;

/* Decoded or to-be-encoded pixels. gray: 1 byte per pixel, no alpha.
 * Otherwise RGBA, 8 bits per channel, non-premultiplied; `alpha` says whether the
 * alpha channel carries information (false means every alpha byte is 255). */
typedef struct {
  uint32_t w, h;
  bool gray, alpha;
  uint8_t *px;
} iio_bitmap;

bool iio_bitmap_alloc(iio_bitmap *b, uint32_t w, uint32_t h, bool gray);
void iio_bitmap_free(iio_bitmap *b);
bool iio_bitmap_to_rgba(iio_bitmap *b); /* gray -> RGBA in place */

/* Growable byte buffer. Writes after an allocation failure are dropped and `oom` set. */
typedef struct { uint8_t *p; size_t n, cap; bool oom; } iio_buf;
void iio_buf_put(iio_buf *b, const void *d, size_t n);
void iio_buf_u8(iio_buf *b, uint8_t v);
void iio_buf_be16(iio_buf *b, uint16_t v);
void iio_buf_be32(iio_buf *b, uint32_t v);
void iio_buf_le16(iio_buf *b, uint16_t v);
void iio_buf_le32(iio_buf *b, uint32_t v);
void iio_buf_free(iio_buf *b);

/* Checked little/big-endian reads; callers check bounds first. */
static inline uint16_t rd_le16(const uint8_t *p) { return (uint16_t)(p[0] | p[1] << 8); }
static inline uint32_t rd_le32(const uint8_t *p) { return (uint32_t)p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24; }
static inline uint16_t rd_be16(const uint8_t *p) { return (uint16_t)(p[0] << 8 | p[1]); }
static inline uint32_t rd_be32(const uint8_t *p) { return (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3]; }
/* a + b <= limit without overflow */
static inline bool fits(size_t a, size_t b, size_t limit) { return a <= limit && b <= limit - a; }

/* Result of walking a container's structure (cheap; no pixel decoding). */
typedef struct {
  size_t count;          /* images found so far */
  size_t complete;       /* leading images whose bytes are all present */
  bool end;              /* the container's end was reached inside the data */
  void *priv;            /* codec-owned */
  void (*free_priv)(void *);
} iio_scan;

/* Frames handed to an encoder. */
typedef struct { iio_bitmap bm; CFDictionaryRef props; } iio_frame;
typedef struct {
  iio_frame *frames;
  size_t count;
  CFDictionaryRef container; /* CGImageDestinationSetProperties, may be NULL */
  iio_buf out;
} iio_enc;

typedef struct iio_codec {
  const char *uti;
  const char *name;                           /* for T0 UNSUPPORTED tags */
  int (*sniff)(const uint8_t *p, size_t n);   /* 1 match, 0 no, -1 need more bytes */
  iio_rc (*scan)(iio_in in, iio_scan *s);
  void (*container_props)(iio_in in, const iio_scan *s, CFMutableDictionaryRef d); /* optional */
  iio_rc (*frame_props)(iio_in in, const iio_scan *s, size_t i, CFMutableDictionaryRef d);
  iio_rc (*decode)(iio_in in, const iio_scan *s, size_t i, iio_bitmap *out);
  iio_rc (*encode)(iio_enc *e);               /* NULL: not writable */
} iio_codec;

extern const iio_codec iio_png, iio_jpeg, iio_gif, iio_tiff, iio_webp, iio_bmp, iio_ico, iio_icns;
const iio_codec *const *iio_codecs(size_t *n);
const iio_codec *iio_codec_for_uti(const char *uti);

/* Embedded codecs reused by containers (ICO and ICNS carry PNG; ICO carries DIB). */
iio_rc iio_png_decode_mem(const uint8_t *p, size_t n, iio_bitmap *out);
iio_rc iio_png_info_mem(const uint8_t *p, size_t n, uint32_t *w, uint32_t *h, int *depth, bool *alpha, bool *gray, bool *indexed);
iio_rc iio_png_encode_bitmap(const iio_bitmap *bm, CFDictionaryRef props, iio_buf *out);
typedef struct { uint32_t w, h; int bpp; bool indexed, alpha, top_down; } iio_dib_info;
/* `ico`: height is doubled and an AND mask follows the XOR bitmap. */
iio_rc iio_dib_info_mem(const uint8_t *p, size_t n, bool ico, iio_dib_info *info);
iio_rc iio_dib_decode_mem(const uint8_t *p, size_t n, size_t pixel_off, bool ico, iio_bitmap *out);

/* Properties */
void iio_set_int(CFMutableDictionaryRef d, CFStringRef k, long long v);
void iio_set_double(CFMutableDictionaryRef d, CFStringRef k, double v);
void iio_set_bool(CFMutableDictionaryRef d, CFStringRef k, bool v);
void iio_set_str(CFMutableDictionaryRef d, CFStringRef k, const char *s, size_t n);
CFMutableDictionaryRef iio_sub(CFMutableDictionaryRef d, CFStringRef k); /* get-or-create, borrowed */
void iio_set_basic(CFMutableDictionaryRef d, uint32_t w, uint32_t h, int depth, bool gray, bool alpha, bool indexed);
bool iio_get_int(CFDictionaryRef d, CFStringRef k, long long *v);
bool iio_get_double(CFDictionaryRef d, CFStringRef k, double *v);
bool iio_get_bool(CFDictionaryRef d, CFStringRef k, bool *v);
bool iio_get_str(CFDictionaryRef d, CFStringRef k, char *buf, size_t size);
CFDictionaryRef iio_get_dict(CFDictionaryRef d, CFStringRef k);

/* EXIF / TIFF tag structures */
/* Parse a TIFF-structured block (EXIF payload or a TIFF file) starting at its byte-order
 * mark; `ifd_index` selects the IFD in the IFD0 chain. Fills {TIFF}, {Exif} and the
 * top-level Orientation. Returns false when the block is malformed. */
bool iio_exif_props(const uint8_t *p, size_t n, size_t ifd_index, CFMutableDictionaryRef d);
/* Build an EXIF TIFF block (big-endian) from Orientation, {TIFF} and {Exif} properties.
 * Returns false when there is nothing to write. */
bool iio_exif_build(CFDictionaryRef props, iio_buf *out);
int iio_orientation(CFDictionaryRef props); /* 1..8, 0 when absent or invalid */

/* Orientation transform for thumbnails (EXIF 1..8 applied to the stored pixels). */
bool iio_bitmap_orient(iio_bitmap *b, int orientation);
bool iio_bitmap_downscale(iio_bitmap *b, uint32_t max_side);

/* T0 UNSUPPORTED reporting (contracts v0 addendum). */
void iio_unsupported(const char *what);

bool iio_is_heif_uti(const char *uti);
bool iio_looks_heif(const uint8_t *p, size_t n);

#endif
