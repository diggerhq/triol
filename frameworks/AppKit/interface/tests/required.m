// Required surface from the U01-3 ticket, with Apple's public signatures.
// Each override must match the superclass declaration (-Wmismatched-*), and
// each [super ...] call must find it (-Wobjc-method-access). -Werror turns
// a missing or retyped selector into a compile failure.
#import <AppKit/AppKit.h>

@interface ProbeResponder : NSResponder
@end
@implementation ProbeResponder
- (void)mouseDown:(NSEvent *)e { [super mouseDown:e]; }
- (void)mouseUp:(NSEvent *)e { [super mouseUp:e]; }
- (void)mouseDragged:(NSEvent *)e { [super mouseDragged:e]; }
- (void)keyDown:(NSEvent *)e { [super keyDown:e]; }
- (void)keyUp:(NSEvent *)e { [super keyUp:e]; }
- (void)flagsChanged:(NSEvent *)e { [super flagsChanged:e]; }
- (BOOL)acceptsFirstResponder { return [super acceptsFirstResponder]; }
- (BOOL)becomeFirstResponder { return [super becomeFirstResponder]; }
- (BOOL)resignFirstResponder { return [super resignFirstResponder]; }
- (NSResponder *)nextResponder { return [super nextResponder]; }
- (void)setNextResponder:(NSResponder *)r { [super setNextResponder:r]; }
@end

@interface ProbeEvent : NSEvent
@end
@implementation ProbeEvent
- (NSEventType)type { return [super type]; }
- (NSString *)characters { return [super characters]; }
- (NSString *)charactersIgnoringModifiers { return [super charactersIgnoringModifiers]; }
- (NSEventModifierFlags)modifierFlags { return [super modifierFlags]; }
- (NSPoint)locationInWindow { return [super locationInWindow]; }
- (NSWindow *)window { return [super window]; }
@end

@interface ProbeView : NSView
@end
@implementation ProbeView
- (instancetype)initWithFrame:(NSRect)r { return [super initWithFrame:r]; }
- (NSRect)bounds { return [super bounds]; }
- (NSRect)frame { return [super frame]; }
- (void)setFrame:(NSRect)r { [super setFrame:r]; }
- (void)setFrameSize:(NSSize)s { [super setFrameSize:s]; }
- (NSPoint)convertPoint:(NSPoint)p fromView:(NSView *)v { return [super convertPoint:p fromView:v]; }
- (NSRect)convertRect:(NSRect)r toView:(NSView *)v { return [super convertRect:r toView:v]; }
- (void)setNeedsDisplay:(BOOL)f { [super setNeedsDisplay:f]; }
- (NSArray *)subviews { return [super subviews]; }
- (void)addSubview:(NSView *)v { [super addSubview:v]; }
- (NSView *)superview { return [super superview]; }
- (NSWindow *)window { return [super window]; }
- (void)drawRect:(NSRect)r { [super drawRect:r]; }
@end

@interface ProbeWindow : NSWindow
@end
@implementation ProbeWindow
- (instancetype)initWithContentRect:(NSRect)r styleMask:(NSWindowStyleMask)s
                            backing:(NSBackingStoreType)b defer:(BOOL)d {
    return [super initWithContentRect:r styleMask:s backing:b defer:d];
}
- (NSView *)contentView { return [super contentView]; }
- (BOOL)makeFirstResponder:(NSResponder *)r { return [super makeFirstResponder:r]; }
- (NSResponder *)firstResponder { return [super firstResponder]; }
- (void)sendEvent:(NSEvent *)e { [super sendEvent:e]; }
@end

@interface ProbeApplication : NSApplication
@end
@implementation ProbeApplication
+ (NSApplication *)sharedApplication { return [super sharedApplication]; }
- (NSEvent *)nextEventMatchingMask:(NSEventMask)m untilDate:(NSDate *)d
                            inMode:(NSRunLoopMode)mode dequeue:(BOOL)q {
    return [super nextEventMatchingMask:m untilDate:d inMode:mode dequeue:q];
}
- (void)sendEvent:(NSEvent *)e { [super sendEvent:e]; }
@end

// The tracking-loop call U03 makes today through U03NextEvent().
NSEvent *ProbeTrack(void) {
    return [NSApp nextEventMatchingMask:NSEventMaskLeftMouseUp | NSEventMaskLeftMouseDragged
                              untilDate:nil
                                 inMode:NSEventTrackingRunLoopMode
                                dequeue:YES];
}
