// SPDX-License-Identifier: Apache-2.0
#include <CoreGraphics/CGBitmapContext.h>
#include <CoreGraphics/CGContext.h>
#include <string.h>
#include <unistd.h>

extern int paintGeometry(CGContextRef, CGImageRef, int);
int pixels(void) {
  unsigned char tile[] = {255, 0, 0, 255, 0, 255, 0, 255};
  unsigned char output[2][6][4];
  CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
  if (!rgb)
    return 12;
  CGContextRef source = CGBitmapContextCreate(
      tile, 2, 1, 8, 8, rgb, (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
  if (!source)
    return 13;
  CGImageRef image = CGBitmapContextCreateImage(source);
  if (!image)
    return 14;
  for (int tiled = 0; tiled <= 1; ++tiled) {
    memset(output, 255, sizeof output);
    CGContextRef target = CGBitmapContextCreate(
        output, 6, 2, 8, 24, rgb, (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    if (!target)
      return 15;
    CGContextSetBlendMode(target, kCGBlendModeCopy);
    CGContextSetInterpolationQuality(target, kCGInterpolationNone);
    int rc = paintGeometry(target, image, tiled);
    if (rc)
      return rc;
    for (int y = 0; y < 2; ++y)
      for (int x = 0; x < 6; ++x) {
        const unsigned char zero[4] = {0};
        const unsigned char *expected = tiled || (y == 1 && (x == 1 || x == 2))
                                            ? tile + 4 * ((x + 1) % 2)
                                            : zero;
        if (memcmp(output[y][x], expected, 4))
          return 20 + 12 * tiled + 6 * y + x;
      }
    CGContextRelease(target);
  }
  CGImageRelease(image);
  CGContextRelease(source);
  CGColorSpaceRelease(rgb);
  write(2, "pixels passed\n", 14);
  return 0;
}
