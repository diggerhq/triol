// Tirol AppKit interface: NSApplication. Declarations only (see AppKitDefines.h).
#ifndef TIROL_NSAPPLICATION_H
#define TIROL_NSAPPLICATION_H

#import <AppKit/NSResponder.h>
#import <AppKit/NSEvent.h>

@class NSWindow;

APPKIT_EXTERN NSRunLoopMode NSModalPanelRunLoopMode;
APPKIT_EXTERN NSRunLoopMode NSEventTrackingRunLoopMode;

@interface NSApplication : NSResponder {
    TIROL_IVARS_NSApplication
}
+ (NSApplication *)sharedApplication;

- (NSWindow *)keyWindow;
- (NSWindow *)mainWindow;
- (NSArray *)windows;         // NSArray<NSWindow *> in Apple's docs
- (NSEvent *)currentEvent;
- (BOOL)isRunning;

- (void)run;
- (void)stop:(id)sender;
- (void)terminate:(id)sender;
- (void)finishLaunching;

- (NSEvent *)nextEventMatchingMask:(NSEventMask)mask
                         untilDate:(NSDate *)expiration
                            inMode:(NSRunLoopMode)mode
                           dequeue:(BOOL)deqFlag;
- (void)postEvent:(NSEvent *)event atStart:(BOOL)atStart;
- (void)sendEvent:(NSEvent *)event;
- (void)updateWindows;
@end

// The shared application, set by +sharedApplication.
APPKIT_EXTERN id NSApp;

#endif
