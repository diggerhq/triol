/* Tirol CoreText framesetter and frames (Q03). Original code.
 * Rectangular paths only; other shapes trap as UNSUPPORTED ct_frame_nonrect_path.
 * Lines stack from the top of the rectangle: first baseline at top - ascent,
 * each next baseline lower by the previous line's descent + leading plus its
 * own ascent. A line is visible while its descent stays inside the rectangle.
 * Line origins are relative to the rectangle's origin, as CTFrameGetLineOrigins reports. */
#include "ct_internal.h"

#include <math.h>
#include <stdlib.h>

CTFramesetterRef CTFramesetterCreateWithAttributedString(CFAttributedStringRef s) {
  struct __CTFramesetter *f = ct_new(CT_FRAMESETTER, sizeof(*f));
  f->ts = CTTypesetterCreateWithAttributedString(s);
  return f;
}
CTTypesetterRef CTFramesetterGetTypesetter(CTFramesetterRef f) { return f->ts; }

/* Lays out [range) into width x height; fills lines/origins when given. Returns the visible end. */
static CFIndex layout(CTFramesetterRef fs, CFRange range, double width, double height, CFMutableArrayRef lines,
                      CGPoint **origins, double *usedW, double *usedH) {
  CFAttributedStringRef as = fs->ts->str;
  CFIndex n = CFAttributedStringGetLength(as);
  if (range.length == 0) range.length = n - range.location;
  CFIndex end = range.location + range.length, pos = range.location;
  double y = height, maxW = 0, bottom = height;
  size_t cap = 0, count = 0;
  CGPoint *o = NULL;
  while (pos < end) {
    CFIndex len = CTTypesetterSuggestLineBreak(fs->ts, pos, width);
    if (len <= 0) len = 1;
    if (pos + len > end) len = end - pos;
    CTLineRef l = CTTypesetterCreateLine(fs->ts, CFRangeMake(pos, len));
    double a, d, lead, w = CTLineGetTypographicBounds(l, &a, &d, &lead);
    double base = (count == 0) ? height - a : y - a;
    if (base - d < -1e-9) { CFRelease(l); break; }
    if (lines) CFArrayAppendValue(lines, l);
    if (count == cap) { cap = cap ? cap * 2 : 16; o = realloc(o, cap * sizeof(*o)); if (!o) abort(); }
    o[count++] = CGPointMake(0, base);
    w -= CTLineGetTrailingWhitespaceWidth(l);
    if (w > maxW) maxW = w;
    bottom = base - d;
    y = base - d - lead;
    CFRelease(l);
    pos += len;
  }
  if (origins) *origins = o; else free(o);
  if (usedW) *usedW = maxW;
  if (usedH) *usedH = height - bottom;
  return pos;
}

CTFrameRef CTFramesetterCreateFrame(CTFramesetterRef fs, CFRange range, CGPathRef path, CFDictionaryRef attrs) {
  (void)attrs;
  CGRect r;
  if (!path || !CGPathIsRect(path, &r)) ct_unsupported_nonrect();
  r = CGRectStandardize(r);
  struct __CTFrame *f = ct_new(CT_FRAME, sizeof(*f));
  CFIndex n = CFAttributedStringGetLength(fs->ts->str);
  if (range.length == 0) range.length = n - range.location;
  f->range = range;
  f->path = CGPathRetain(path);
  f->lines = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks);
  CFIndex visEnd = layout(fs, range, r.size.width, r.size.height, f->lines, &f->origins, NULL, NULL);
  f->visible = CFRangeMake(range.location, visEnd - range.location);
  return f;
}

CGSize CTFramesetterSuggestFrameSizeWithConstraints(CTFramesetterRef fs, CFRange range, CFDictionaryRef attrs,
                                                    CGSize constraints, CFRange *fit) {
  (void)attrs;
  double w = constraints.width > 0 ? constraints.width : 1e9, h = constraints.height > 0 ? constraints.height : 1e9;
  double uw, uh;
  CFIndex n = CFAttributedStringGetLength(fs->ts->str);
  if (range.length == 0) range.length = n - range.location;
  CFIndex e = layout(fs, range, w, h, NULL, NULL, &uw, &uh);
  if (fit) *fit = CFRangeMake(range.location, e - range.location);
  return CGSizeMake(ceil(uw), ceil(uh));
}

CFRange CTFrameGetStringRange(CTFrameRef f) { return f->range; }
CFRange CTFrameGetVisibleStringRange(CTFrameRef f) { return f->visible; }
CGPathRef CTFrameGetPath(CTFrameRef f) { return f->path; }
CFArrayRef CTFrameGetLines(CTFrameRef f) { return f->lines; }
void CTFrameGetLineOrigins(CTFrameRef f, CFRange r, CGPoint out[]) {
  CFIndex n = CFArrayGetCount(f->lines);
  if (r.length == 0) r.length = n - r.location;
  for (CFIndex i = 0; i < r.length; i++) out[i] = f->origins[r.location + i];
}
void CTFrameDraw(CTFrameRef f, CGContextRef ctx) {
  CGRect r;
  CGPathIsRect(f->path, &r);
  r = CGRectStandardize(r);
  for (CFIndex i = 0; i < CFArrayGetCount(f->lines); i++)
    ct_line_draw_at(CFArrayGetValueAtIndex(f->lines, i), ctx, r.origin.x + f->origins[i].x, r.origin.y + f->origins[i].y);
}
