/* Tirol ImageIO (Q04): JPEG and WebP fixtures, made with the pinned libjpeg-turbo and
 * libwebp encoders (their output is frozen by sha256 in vectors/v0.json, so a change
 * of encoder pin shows up as a fixture mismatch, not as a silent new reference).
 * The test image is the same pattern as tests/gen.py. Original code.
 * Usage: gen_lossy OUTDIR */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <jpeglib.h>
#include <webp/encode.h>
#include <webp/mux.h>

static const char *outdir;

static void put(const char *name, const uint8_t *p, size_t n) {
  char path[1024];
  snprintf(path, sizeof path, "%s/%s", outdir, name);
  FILE *f = fopen(path, "wb");
  if (!f || fwrite(p, 1, n, f) != n || fclose(f)) { fprintf(stderr, "gen_lossy: cannot write %s\n", path); exit(1); }
}

/* Same formula as gen.py pattern(). */
static uint8_t *pattern(int w, int h, int alpha, int shift) {
  uint8_t *o = malloc((size_t)w * h * 4), *q = o;
  int dw = w > 1 ? w - 1 : 1, dh = h > 1 ? h - 1 : 1, dwh = w + h > 2 ? w + h - 2 : 1;
  for (int y = 0; y < h; y++)
    for (int x = 0; x < w; x++) {
      *q++ = (uint8_t)(x * 255 / dw + shift);
      *q++ = (uint8_t)(y * 255 / dh);
      *q++ = (uint8_t)(((x ^ y) * 16) & 255);
      *q++ = alpha ? (uint8_t)(255 - (x + y) * 255 / dwh) : 255;
    }
  return o;
}

/* Minimal big-endian EXIF: IFD0 with Orientation and Make (same as gen.py exif_block). */
static size_t exif_block(uint8_t *b, int orientation, const char *make) {
  size_t ml = strlen(make) + 1, n = 0;
  uint8_t hdr[] = {'M', 'M', 0, 42, 0, 0, 0, 8, 0, 2};
  memcpy(b, hdr, sizeof hdr); n = sizeof hdr;
  uint8_t e1[] = {0x01, 0x0F, 0, 2, 0, 0, 0, (uint8_t)ml, 0, 0, 0, 38}; /* Make at offset 8+2+24+4 */
  uint8_t e2[] = {0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, (uint8_t)orientation, 0, 0};
  memcpy(b + n, e1, 12); n += 12;
  memcpy(b + n, e2, 12); n += 12;
  memset(b + n, 0, 4); n += 4;
  memcpy(b + n, make, ml); n += ml;
  return n;
}

typedef struct { int gray, cmyk, progressive, quality, density, orient; } jopt;

static void jpeg(const char *name, int w, int h, jopt o, int cut_pct) { /* cut_pct: keep that % of the file */
  struct jpeg_compress_struct c;
  struct jpeg_error_mgr err;
  unsigned char *buf = NULL;
  unsigned long len = 0;
  c.err = jpeg_std_error(&err);
  jpeg_create_compress(&c);
  jpeg_mem_dest(&c, &buf, &len);
  c.image_width = (JDIMENSION)w;
  c.image_height = (JDIMENSION)h;
  c.input_components = o.gray ? 1 : 4;
  c.in_color_space = o.gray ? JCS_GRAYSCALE : o.cmyk ? JCS_CMYK : JCS_EXT_RGBX;
  jpeg_set_defaults(&c);
  jpeg_set_quality(&c, o.quality, TRUE);
  if (o.progressive) jpeg_simple_progression(&c);
  c.density_unit = 1;
  c.X_density = c.Y_density = (UINT16)o.density;
  jpeg_start_compress(&c, TRUE);
  if (o.orient) {
    uint8_t ex[128] = "Exif\0\0";
    size_t n = 6 + exif_block(ex + 6, o.orient, "Tirol");
    jpeg_write_marker(&c, JPEG_APP0 + 1, ex, (unsigned)n);
  }
  uint8_t *px = pattern(w, h, 0, 0), *row = malloc((size_t)w * 4);
  while (c.next_scanline < c.image_height) {
    int y = (int)c.next_scanline;
    for (int x = 0; x < w; x++) {
      const uint8_t *p = px + ((size_t)y * w + x) * 4;
      if (o.gray) row[x] = (uint8_t)((x * 7 + y * 19) & 255); /* gen.py gray_pattern */
      else if (o.cmyk) { row[x * 4] = p[0]; row[x * 4 + 1] = p[1]; row[x * 4 + 2] = p[2]; row[x * 4 + 3] = 40; }
      else memcpy(row + x * 4, p, 4);
    }
    JSAMPROW r = row;
    jpeg_write_scanlines(&c, &r, 1);
  }
  jpeg_finish_compress(&c);
  jpeg_destroy_compress(&c);
  put(name, buf, cut_pct ? (size_t)len * (size_t)cut_pct / 100 : len);
  free(buf); free(px); free(row);
}

static void webp_still(const char *name, int w, int h, int alpha, int lossless, const char *exif_make, int orient, size_t cut) {
  uint8_t *px = pattern(w, h, alpha, 0), *out = NULL;
  size_t n = lossless ? WebPEncodeLosslessRGBA(px, w, h, w * 4, &out) : WebPEncodeRGBA(px, w, h, w * 4, 90.0f, &out);
  if (!n) { fprintf(stderr, "gen_lossy: webp encode failed\n"); exit(1); }
  if (exif_make) {
    WebPMux *mux = WebPMuxNew();
    WebPData img = {out, n}, ex, asm_ = {NULL, 0};
    uint8_t eb[128];
    ex.bytes = eb; ex.size = exif_block(eb, orient, exif_make);
    if (!mux || WebPMuxSetImage(mux, &img, 1) != WEBP_MUX_OK || WebPMuxSetChunk(mux, "EXIF", &ex, 1) != WEBP_MUX_OK ||
        WebPMuxAssemble(mux, &asm_) != WEBP_MUX_OK) { fprintf(stderr, "gen_lossy: mux failed\n"); exit(1); }
    put(name, asm_.bytes, asm_.size);
    WebPDataClear(&asm_);
    WebPMuxDelete(mux);
  } else {
    put(name, out, cut && cut < n ? cut : n);
  }
  WebPFree(out); free(px);
}

static void webp_anim(const char *name, size_t cut) {
  const int w = 16, h = 12, delays[3] = {100, 200, 50};
  WebPAnimEncoderOptions eo;
  WebPConfig cfg;
  if (!WebPAnimEncoderOptionsInit(&eo) || !WebPConfigInit(&cfg)) exit(1);
  eo.anim_params.loop_count = 0;
  eo.allow_mixed = 0;
  eo.minimize_size = 0;
  eo.kmin = 0; eo.kmax = 1; /* every frame a keyframe: frames decode independently */
  cfg.lossless = 1;
  WebPAnimEncoder *enc = WebPAnimEncoderNew(w, h, &eo);
  int t = 0;
  for (int i = 0; i < 3; i++) {
    WebPPicture pic;
    if (!WebPPictureInit(&pic)) exit(1);
    pic.width = w; pic.height = h; pic.use_argb = 1;
    uint8_t *px = pattern(w, h, 0, i * 60);
    if (!WebPPictureImportRGBA(&pic, px, w * 4) || !WebPAnimEncoderAdd(enc, &pic, t, &cfg)) {
      fprintf(stderr, "gen_lossy: anim add failed\n"); exit(1);
    }
    t += delays[i];
    WebPPictureFree(&pic); free(px);
  }
  WebPData d = {NULL, 0};
  if (!WebPAnimEncoderAdd(enc, NULL, t, NULL) || !WebPAnimEncoderAssemble(enc, &d)) { fprintf(stderr, "gen_lossy: assemble failed\n"); exit(1); }
  put(name, d.bytes, cut && cut < d.size ? cut : d.size);
  WebPDataClear(&d);
  WebPAnimEncoderDelete(enc);
}

int main(int argc, char **argv) {
  if (argc != 2) { fprintf(stderr, "usage: gen_lossy OUTDIR\n"); return 2; }
  outdir = argv[1];
  jpeg("jpeg_rgb_exif6.jpg", 32, 24, (jopt){.quality = 95, .density = 72, .orient = 6}, 0);
  jpeg("jpeg_gray.jpg", 17, 9, (jopt){.gray = 1, .quality = 90, .density = 96}, 0);
  jpeg("jpeg_progressive.jpg", 24, 16, (jopt){.progressive = 1, .quality = 90, .density = 300}, 0);
  jpeg("jpeg_cmyk.jpg", 8, 8, (jopt){.cmyk = 1, .quality = 90, .density = 72}, 0);
  jpeg("neg_jpeg_truncated.jpg", 32, 24, (jopt){.quality = 95, .density = 72}, 75); /* mid-scan */
  webp_still("webp_lossless.webp", 16, 12, 1, 1, NULL, 0, 0);
  webp_still("webp_lossy.webp", 16, 12, 0, 0, NULL, 0, 0);
  webp_still("webp_exif3.webp", 16, 12, 0, 1, "Tirol", 3, 0);
  webp_still("neg_webp_truncated.webp", 16, 12, 1, 1, NULL, 0, 60);
  webp_anim("webp_anim.webp", 0);
  return 0;
}
