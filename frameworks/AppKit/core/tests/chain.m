#import "Core.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
extern int live;
_Noreturn void U01Unsupported(const char *reason) {
    fprintf(stderr, "T0 UNSUPPORTED 0 %s\n", reason);
    exit(77);
}
static int clicks;
@interface Sink : NSResponder
@end
@implementation Sink
- (void)mouseDown:(NSEvent *)e {
    assert([e type] == 1 && [e locationInWindow].x == 4);
    clicks++;
}
@end
int main(int argc, char **argv) {
    (void)argv;
    NSResponder *leaf = [[NSResponder alloc] init];
    Sink *sink = [[Sink alloc] init];
    [leaf setNextResponder:sink];
    if (argc > 1) [sink setNextResponder:leaf];
    NSEvent *e = [[NSEvent alloc] initWithType:1 window:nil location:(NSPoint){4,2}];
    [leaf mouseDown:e];
    assert(clicks == 1);
    [e release];
    [leaf release];
    [sink release];
    assert(!live);
}
