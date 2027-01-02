// Single-window, one-frame experiment for the C05 display harness.
#import "tirol_display.h"
#import <AppKit/NSDisplay.h>
#import <AppKit/NSWindow.h>
#import <AppKit/NSScreen.h>
#import <CoreGraphics/CGWindowPrivate.h>
#import <CoreGraphics/CGBitmapContext.h>
#include "../../../runtime/start/fixtures/xrgb.h"
#include <stdlib.h>

@interface TirolWindow : CGWindow {
    NSWindow *_owner;
    CGContextRef _bitmap;
    int _result;
    BOOL _sent;
    NSString *_title;
    int _level;
    int _titlebarKind;
    BOOL _visible;
    BOOL _key;
    BOOL _main;
}
- (id)initWithDelegate:(NSWindow *)owner;
@end

// The bitmap can outlive its window if another owner retains the context.
// The pinned Onyx2D implementation also invokes this on surface failure.
static void releasePixels(void *info, void *data) {
    free(info);
}

@implementation TirolWindow
- (id)initWithDelegate:(NSWindow *)owner {
    if (!(self = [super init])) return nil;
    _owner = owner;
    NSSize size = [owner frame].size;
    if (!(size.width >= 1 && size.width <= 800 && size.height >= 1 && size.height <= 600)
        || size.width != (unsigned)size.width || size.height != (unsigned)size.height) {
        [self release];
        return nil;
    }
    CGColorSpaceRef space = CGColorSpaceCreateDeviceRGB();
    if (space) {
        // The integral frame bounds above cap the allocation at 1,920,000 bytes.
        size_t stride = (size_t)size.width * 4;
        void *pixels = calloc((size_t)size.height, stride);
        if (pixels) {
            _bitmap = CGBitmapContextCreateWithData(pixels, size.width, size.height, 8,
                stride, space, kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst,
                releasePixels, pixels);
        }
        CGColorSpaceRelease(space);
    }
    if (!_bitmap) { [self release]; return nil; }
    return self;
}
- (void)dealloc {
    if (_bitmap) CGContextRelease(_bitmap);
    [_title release];
    [super dealloc];
}
- (id)delegate { return _owner; }
- (void)setDelegate:(id)value { _owner = value; }
- (void)invalidate { [self hideWindow]; _owner = nil; }
- (void)setTitle:(NSString *)title {
    NSString *next = [title copy];
    [_title release];
    _title = next;
}
- (void)setLevel:(int)level { _level = level; }
- (void)setTitlebarKind:(int)kind { _titlebarKind = kind; }
- (void)placeAboveWindow:(NSInteger)other {
    if (other != 0) [self doesNotRecognizeSelector:_cmd];
    _visible = YES;
}
- (void)makeKey { _key = YES; }
- (void)makeMain { _main = YES; }
- (void)hideWindow { _visible = _key = _main = NO; }
- (BOOL)isVisible { return _visible; }
- (BOOL)isKeyWindow { return _key; }
- (BOOL)isMainWindow { return _main; }
- (NSString *)title { return _title; }
- (int)level { return _level; }
- (int)titlebarKind { return _titlebarKind; }
- (CGFloat)backingScaleFactor { return 1; }
- (CGContextRef)cgContext { return _bitmap; }
- (void)flushBuffer {
    if (_sent || !_owner || !_visible) return;
    _sent = YES;
    CGContextFlush(_bitmap);
    size_t stride = CGBitmapContextGetBytesPerRow(_bitmap);
    size_t h = CGBitmapContextGetHeight(_bitmap);
    size_t w = CGBitmapContextGetWidth(_bitmap);
    _result = 57;
    if (h && h <= 600 && w && w <= 800 && stride <= ~(size_t)0 / h)
        _result = tirol_present_xrgb(CGBitmapContextGetData(_bitmap), stride*h, w, h, stride, 1);
}
- (int)presentationStatus { return _sent ? _result : -1; }
@end
// C05 has no desktop panels or CG display server to query for free space.
@interface TirolScreen : NSScreen
@end
@implementation TirolScreen
- (NSRect)visibleFrame { return [self frame]; }
@end

enum { OutputScale = 2, ScreenWidth = 800 / OutputScale, ScreenHeight = 600 / OutputScale };

@implementation TirolDisplay
// Keep NSDisplay's screen cache and invalidation. Only replace enumeration
// and the origin conversion that would otherwise consult CGMainDisplayID.
- (NSArray<NSScreen *> *)_screensFromDisplays {
    NSRect frame = NSMakeRect(0, 0, ScreenWidth, ScreenHeight);
    NSScreen *screen = [[[TirolScreen alloc] initWithFrame:frame visibleFrame:frame] autorelease];
    if (!screen) return [NSArray array];
    [screen _setBackingScaleFactor:OutputScale];
    return [NSArray arrayWithObject:screen];
}
- (CGFloat)_mainScreenMaxY { return ScreenHeight; }
// No platform palette. NSColor_catalog falls back to the AppKit catalog,
// including the dynamic window background used during NSWindow init.
- (NSColor *)colorWithName:(NSString *)name { return nil; }
// NSWindow registers every new platform window even with no drag types.
// A nil manager selects NSWindow's in-process dragging path.
- (NSDraggingManager *)draggingManager { return nil; }
// With no external stacking list NSApplication enumerates its own windows.
- (NSArray *)orderedWindowNumbers { return [NSArray array]; }
// This capture profile has no pointing device.
- (BOOL)usesPointerController { return NO; }
- (CGWindow *)newWindowWithDelegate:(NSWindow *)owner {
    return [[TirolWindow alloc] initWithDelegate:owner];
}
@end
