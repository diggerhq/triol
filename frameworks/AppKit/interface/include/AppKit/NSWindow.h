// Tirol AppKit interface: NSWindow. Declarations only (see AppKitDefines.h).
#ifndef TIROL_NSWINDOW_H
#define TIROL_NSWINDOW_H

#import <AppKit/NSResponder.h>
#import <AppKit/NSEvent.h>

@class NSView;

typedef NS_OPTIONS(NSUInteger, NSWindowStyleMask) {
    NSWindowStyleMaskBorderless = 0,
    NSWindowStyleMaskTitled = 1 << 0,
    NSWindowStyleMaskClosable = 1 << 1,
    NSWindowStyleMaskMiniaturizable = 1 << 2,
    NSWindowStyleMaskResizable = 1 << 3,
    NSWindowStyleMaskUtilityWindow = 1 << 4,
    NSWindowStyleMaskDocModalWindow = 1 << 6,
    NSWindowStyleMaskNonactivatingPanel = 1 << 7,
    NSWindowStyleMaskUnifiedTitleAndToolbar = 1 << 12,
    NSWindowStyleMaskHUDWindow = 1 << 13,
    NSWindowStyleMaskFullScreen = 1 << 14,
    NSWindowStyleMaskFullSizeContentView = 1 << 15,
};

typedef NS_ENUM(NSUInteger, NSBackingStoreType) {
    NSBackingStoreRetained = 0,
    NSBackingStoreNonretained = 1,
    NSBackingStoreBuffered = 2,
};

// Apple defines the levels from CoreGraphics window levels; only the two
// with fixed documented values are given here.
typedef NSInteger NSWindowLevel;
static const NSWindowLevel NSNormalWindowLevel = 0;
static const NSWindowLevel NSFloatingWindowLevel = 3;

@interface NSWindow : NSResponder {
    TIROL_IVARS_NSWindow
}
- (instancetype)initWithContentRect:(NSRect)contentRect
                          styleMask:(NSWindowStyleMask)style
                            backing:(NSBackingStoreType)backingStoreType
                              defer:(BOOL)flag;

- (NSRect)frame;
- (NSWindowStyleMask)styleMask;
- (NSWindowLevel)level;
- (void)setLevel:(NSWindowLevel)level;
- (NSInteger)windowNumber;

- (NSView *)contentView;      // __kindof NSView * in Apple's docs
- (void)setContentView:(NSView *)contentView;

- (NSResponder *)firstResponder;
- (BOOL)makeFirstResponder:(NSResponder *)responder;

- (void)makeKeyAndOrderFront:(id)sender;
- (void)orderFront:(id)sender;
- (void)orderOut:(id)sender;
- (BOOL)isKeyWindow;
- (BOOL)isMainWindow;
- (BOOL)isVisible;

- (void)sendEvent:(NSEvent *)event;
- (NSEvent *)nextEventMatchingMask:(NSEventMask)mask;
- (NSEvent *)nextEventMatchingMask:(NSEventMask)mask
                         untilDate:(NSDate *)expiration
                            inMode:(NSRunLoopMode)mode
                           dequeue:(BOOL)deqFlag;
- (NSPoint)mouseLocationOutsideOfEventStream;

- (NSWindow *)attachedSheet;
@end

#endif
