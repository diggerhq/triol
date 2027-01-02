// SPDX-License-Identifier: Apache-2.0
#import <AppKit/NSEvent.h>
@class NSView;
int keyEvent(NSView *_Nonnull view, NSEvent *_Nonnull event, int down);
static inline long keyFlags(NSEvent *_Nonnull event) {
  return [event modifierFlags] &
         (NSShiftKeyMask | NSControlKeyMask | NSCommandKeyMask |
          NSAlternateKeyMask | NSAlphaShiftKeyMask);
}
int cancelIfRequested(NSView *_Nonnull view);
