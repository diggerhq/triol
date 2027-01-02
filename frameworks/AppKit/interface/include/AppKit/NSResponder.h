// Tirol AppKit interface: NSResponder. Declarations only (see AppKitDefines.h).
#ifndef TIROL_NSRESPONDER_H
#define TIROL_NSRESPONDER_H

#import <AppKit/AppKitDefines.h>

@class NSEvent;

@interface NSResponder : NSObject {
    TIROL_IVARS_NSResponder
}
- (NSResponder *)nextResponder;
- (void)setNextResponder:(NSResponder *)nextResponder;

- (BOOL)acceptsFirstResponder;
- (BOOL)becomeFirstResponder;
- (BOOL)resignFirstResponder;

// Mouse
- (void)mouseDown:(NSEvent *)event;
- (void)mouseDragged:(NSEvent *)event;
- (void)mouseUp:(NSEvent *)event;
- (void)mouseMoved:(NSEvent *)event;
- (void)mouseEntered:(NSEvent *)event;
- (void)mouseExited:(NSEvent *)event;
- (void)rightMouseDown:(NSEvent *)event;
- (void)rightMouseDragged:(NSEvent *)event;
- (void)rightMouseUp:(NSEvent *)event;
- (void)otherMouseDown:(NSEvent *)event;
- (void)otherMouseDragged:(NSEvent *)event;
- (void)otherMouseUp:(NSEvent *)event;
- (void)scrollWheel:(NSEvent *)event;

// Keys
- (void)keyDown:(NSEvent *)event;
- (void)keyUp:(NSEvent *)event;
- (void)flagsChanged:(NSEvent *)event;
- (BOOL)performKeyEquivalent:(NSEvent *)event;
- (void)interpretKeyEvents:(NSArray *)eventArray;
@end

#endif
