#include "xrgb.h"
extern int getpid(void);
static int (*volatile pid)(void) = getpid;

int main(void) {
  if (pid() <= 0) return 40;
#ifdef HIDPI
  enum { W = 800, H = 480, SCALE = 2 };
#else
  enum { W = 320, H = 200, SCALE = 1 };
#endif
  static unsigned pixels[H][W + 1];
  for (unsigned y = 0; y < H; ++y) {
    for (unsigned x = 0; x < W; ++x)
      pixels[y][x] = ((x & 255) << 16) | ((y & 255) << 8) | ((x ^ y) & 255);
    pixels[y][W] = 0xff00ff; // Row padding must not reach the screen.
  }
  unsigned stride = sizeof(pixels[0]);
  unsigned bytes = sizeof(pixels) - sizeof(unsigned);
  if (tirol_present_xrgb((void *)(~0UL - 2), 4, 1, 1, 4, 1) != 57) return 58;
  if (tirol_present_xrgb(pixels, bytes - 1, W, H, stride, SCALE) != 57 ||
      tirol_present_xrgb(pixels, bytes, W, H, W * 4 - 1, SCALE) != 57 ||
      tirol_present_xrgb(pixels, bytes, W, H, ~0UL, SCALE) != 57 ||
      tirol_present_xrgb(pixels, bytes, W - 1, H, stride, 2) != 57 ||
      tirol_present_xrgb(pixels, bytes, W, H, stride, 0) != 57) return 58;
  int rc = tirol_present_xrgb(pixels, bytes, W, H, stride, SCALE);
#ifdef C05_REPEAT
  if (rc) return rc;
  if (tirol_present_xrgb(pixels, bytes, W - 2, H, stride, SCALE) != 57 ||
      tirol_present_xrgb(pixels, bytes - 1, W, H, stride, SCALE) != 57) return 60;
  for (unsigned y = 0; y < H; ++y)
    for (unsigned x = 0; x < W; ++x)
      pixels[y][x] ^= 0xffffff;
  rc = tirol_present_xrgb(pixels, bytes, W, H, stride, SCALE);
  if (!rc && tirol_present_xrgb(pixels, bytes, W, H, stride, SCALE) != 59) return 61;
#endif
  return rc ? rc : 37;
}
