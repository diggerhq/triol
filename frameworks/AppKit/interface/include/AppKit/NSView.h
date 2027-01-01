// Tirol AppKit interface: NSView. Declarations only (see AppKitDefines.h).
#ifndef TIROL_NSVIEW_H
#define TIROL_NSVIEW_H

#import <AppKit/NSResponder.h>

@class NSWindow;

@interface NSView : NSResponder {
    TIROL_IVARS_NSView
}
- (instancetype)initWithFrame:(NSRect)frameRect;

- (NSWindow *)window;
- (NSView *)superview;
- (NSArray *)subviews;      // NSArray<__kindof NSView *> in Apple's docs
- (void)setSubviews:(NSArray *)subviews;
- (void)addSubview:(NSView *)view;
- (void)removeFromSuperview;
- (BOOL)isDescendantOf:(NSView *)view;

- (NSRect)frame;
- (void)setFrame:(NSRect)frame;
- (void)setFrameOrigin:(NSPoint)newOrigin;
- (void)setFrameSize:(NSSize)newSize;
- (NSRect)bounds;
- (void)setBounds:(NSRect)bounds;
- (BOOL)isFlipped;
- (BOOL)isHidden;
- (void)setHidden:(BOOL)hidden;

- (NSPoint)convertPoint:(NSPoint)point fromView:(NSView *)view;
- (NSPoint)convertPoint:(NSPoint)point toView:(NSView *)view;
- (NSRect)convertRect:(NSRect)rect fromView:(NSView *)view;
- (NSRect)convertRect:(NSRect)rect toView:(NSView *)view;

- (NSView *)hitTest:(NSPoint)point;

- (BOOL)needsDisplay;
- (void)setNeedsDisplay:(BOOL)needsDisplay;
- (void)setNeedsDisplayInRect:(NSRect)invalidRect;
- (void)display;
- (void)drawRect:(NSRect)dirtyRect;

- (BOOL)wantsLayer;
- (void)setWantsLayer:(BOOL)wantsLayer;
@end

#endif
