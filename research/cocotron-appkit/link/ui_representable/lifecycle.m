// SPDX-License-Identifier: Apache-2.0
#import <AppKit/NSApplication.h>
extern int exercise(void);
int main(void) {
    @autoreleasepool {
        if (![NSApplication sharedApplication]) return 40;
        return exercise();
    }
}
