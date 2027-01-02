// Single-window, one-frame experiment for the C05 display harness.
#import "tirol_display.h"
#import <AppKit/NSDisplay.h>
#import <AppKit/NSWindow.h>
#import <AppKit/NSScreen.h>
#ifdef TIROL_CG_SCREEN_ID
#import <CoreGraphics/CGDirectDisplay.h>
#endif
#import <CoreGraphics/CGWindowPrivate.h>
#import <CoreGraphics/CGBitmapContext.h>
#include "../../../runtime/start/fixtures/xrgb.h"

#ifdef TIROL_SERIAL_KEYS
#import <AppKit/NSApplication.h>
#import <AppKit/NSEvent.h>
#import <Foundation/NSTimer.h>
#import <Foundation/NSProcessInfo.h>
#include <unistd.h>
#include <string.h>

@interface NSWindow (TirolPlatformFocus)
- (void)platformWindowActivated:(CGWindow *)window displayIfNeeded:(BOOL)display;
@end
#endif

@interface TirolWindow : CGWindow {
    NSWindow *_owner;
    CGContextRef _bitmap;
    int _result;
#ifdef TIROL_TWO_SUBMITS
    unsigned _sent;
#else
    BOOL _sent;
#endif
    NSString *_title;
    int _level;
    int _titlebarKind;
    BOOL _visible;
    BOOL _key;
    BOOL _main;
}
- (id)initWithDelegate:(NSWindow *)owner;
@end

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
        _bitmap = CGBitmapContextCreate(NULL, size.width, size.height, 8, 0, space,
            kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst);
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
#ifdef TIROL_SERIAL_KEYS
- (void)makeKey {
    if (!_visible || !_owner || _key) return;
    // AppKit calls back into makeKey while accepting platform focus.
    _key = YES;
    [_owner platformWindowActivated:self displayIfNeeded:NO];
}
#else
- (void)makeKey { _key = YES; }
#endif
- (void)makeMain { _main = YES; }
- (void)hideWindow { _visible = _key = _main = NO; }
// This single-frame backend has no minimized state. Hiding orders the window out.
- (BOOL)isMiniaturized { return NO; }
- (BOOL)isVisible { return _visible; }
- (BOOL)isKeyWindow { return _key; }
- (BOOL)isMainWindow { return _main; }
- (NSString *)title { return _title; }
- (int)level { return _level; }
- (int)titlebarKind { return _titlebarKind; }
- (CGFloat)backingScaleFactor { return 1; }
- (CGContextRef)cgContext { return _bitmap; }
- (void)flushBuffer {
#ifdef TIROL_TWO_SUBMITS
    // The repeat transport accepts two submissions, even for identical pixels.
    if (_sent >= 2 || !_owner || !_visible) return;
    ++_sent;
#else
    if (_sent || !_owner || !_visible) return;
    _sent = YES;
#endif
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
#ifdef TIROL_SERIAL_KEYS
// Start polling only when AppKit enters its event wait. The display
// singleton and this timer live for the lifetime of the one guest task.
- (void)willWaitForEvents {
    static NSTimer *inputTimer;
    if (!inputTimer)
        inputTimer = [NSTimer scheduledTimerWithTimeInterval:0.02 target:self
            selector:@selector(tirolReadKey:) userInfo:nil repeats:YES];
}
- (void)tirolReadKey:(NSTimer *)timer {
    NSWindow *window = [NSApp keyWindow];
    if (!window || ![window isVisible]) return;
    unsigned char byte;
    if (read(0, &byte, 1) != 1) return;
    static const char plain[] = "abcdefghijklmnopqrstuvwxyz \r\t\b\033";
    static const unsigned char codes[] = {0,11,8,2,14,3,5,4,34,38,40,37,46,45,31,35,12,15,1,17,32,9,13,7,16,6,49,36,48,51,53};
    _Static_assert(sizeof codes == sizeof plain - 1, "key map");
    BOOL shift = byte >= 'A' && byte <= 'Z';
    unsigned char lower = shift ? byte + ('a' - 'A') : byte;
    const char *match = lower ? strchr(plain, lower) : NULL;
    if (!match) return;
    NSString *text = [NSString stringWithCharacters:(unichar[]){byte} length:1];
    NSTimeInterval now = [[NSProcessInfo processInfo] systemUptime];
    for (int i = 0; i < 2; ++i) {
        NSEvent *event = [NSEvent keyEventWithType:i ? NSKeyUp : NSKeyDown
            location:NSMakePoint(0,0) modifierFlags:shift ? NSShiftKeyMask : 0
            timestamp:now windowNumber:[window windowNumber] context:nil
            characters:text charactersIgnoringModifiers:text isARepeat:NO
            keyCode:codes[match - plain]];
        if (event) [NSApp postEvent:event atStart:NO];
    }
}
#endif
// Keep NSDisplay's cache and invalidation, with fixed CPU geometry.
- (NSArray<NSScreen *> *)_screensFromDisplays {
    NSRect frame = NSMakeRect(0, 0, ScreenWidth, ScreenHeight);
    NSScreen *screen = [[[TirolScreen alloc] initWithFrame:frame visibleFrame:frame] autorelease];
    if (!screen) return [NSArray array];
#ifdef TIROL_CG_SCREEN_ID
    // The single CPU surface corresponds to the first active CG display.
    // Preserve kCGNullDirectDisplay when the backend has no active display.
    [screen setCgDirectDisplayID:CGMainDisplayID()];
#endif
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
