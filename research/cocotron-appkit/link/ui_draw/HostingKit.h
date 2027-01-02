// SPDX-License-Identifier: Apache-2.0
#include <AppKit/NSView.h>
#include <Foundation/NSCoder.h>
typedef NSCoder *TirolHostingCoderRef;
#include <AppKit/NSColor.h>
#include <AppKit/NSGraphics.h>
#include <unistd.h>
static inline void fill(int x, int y, int w, int h, unsigned rgb) {
  [[NSColor colorWithDeviceRed:((rgb >> 16) & 255) / 255.0
                         green:((rgb >> 8) & 255) / 255.0
                          blue:(rgb & 255) / 255.0
                         alpha:1] setFill];
  NSRectFill(NSMakeRect(x, y, w, h));
}
static inline void mark(void) { write(2, "Swift.draw\n", 11); }
