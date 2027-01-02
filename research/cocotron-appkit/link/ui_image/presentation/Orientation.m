// SPDX-License-Identifier: Apache-2.0
#import "Orientation.h"
#include <unistd.h>

_Static_assert(__builtin_types_compatible_p(BOOL, _Bool), "requires arm64 Darwin BOOL");


int CheckOrientation(NSView *view, int flipped) {
    if (![view respondsToSelector:@selector(setTopDown:)]) return 0;
    id<OrientationInput> input = (id<OrientationInput>)view;
    [input setTopDown:YES];
    if (![view isFlipped]) return 0;
    [input setTopDown:NO];
    if ([view isFlipped]) return 0;
    [input setTopDown:flipped != 0];
    if ([view isFlipped] != (flipped != 0)) return 0;
    write(2, "Swift BOOL Y/N\n", 15);
    return 1;
}
