// SPDX-License-Identifier: Apache-2.0
#include "Foundation.h"
extern void NSLog(NSString *format, ...);
extern long write(int, const void *, unsigned long);

// C06 passes the A08 nonce as lowercase hex in argv[1].
static int echo(const char *hex) {
    unsigned char bytes[16] = {0};
    for (unsigned i = 0; i < 32; ++i) {
        char c = hex[i];
        int d = c >= '0' && c <= '9' ? c - '0' :
                c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1;
        if (d < 0) return 1;
        bytes[i / 2] = bytes[i / 2] * 16 + d;
    }
    return hex[32] || write(1, bytes, sizeof bytes) != sizeof bytes;
}

int main(int argc, char **argv) {
    if (argc != 2 || echo(argv[1])) return 1;
    @autoreleasepool {
        NSString *name = @"Tirol";
        NSArray *names = @[name];
        if ([names count] != 1 || [names objectAtIndex:0] != name ||
            [name length] != 5) return 2;
        NSLog(@"Hello, %@", @"Tirol");
    }
    return 0;
}
