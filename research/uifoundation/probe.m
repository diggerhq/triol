#import <AppKit/NSTextTab.h>

int main(void) {
    @autoreleasepool {
        NSTextTab *a = [[NSTextTab alloc] initWithType:NSCenterTabStopType location:12.5];
        NSTextTab *b = [[NSTextTab alloc] initWithType:NSRightTabStopType location:36];
        BOOL ok = a && b && [a location] == 12.5 && [a alignment] == NSTextAlignmentCenter
            && [a tabStopType] == NSCenterTabStopType && [b tabStopType] == NSRightTabStopType
            && [a options] && [[a options] count] == 0
            && [a compare:b] == NSOrderedAscending && [b compare:a] == NSOrderedDescending;
        [a release];
        [b release];
        return ok ? 0 : 1;
    }
}
