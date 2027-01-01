/* Test configuration only: recording objc_msgSend stand-in for R01.
 * Under -fobjc-runtime=macosx a SEL is the selector's C string. It returns 5
 * for 'length'/'count', 'O' for characterAtIndex:, and writes 'O' for
 * getCharacters:range:. x86_64 and arm64 SysV pass NSRange by value in two
 * integer registers, so it arrives as two NSUInteger varargs here. */
#include <stdarg.h>
#include <stdint.h>
#include <string.h>
char stub_last_sel[64];
uintptr_t stub_last_self;
unsigned long stub_last_arg, stub_last_loc, stub_last_len;
long objc_msgSend(void *self, const char *sel, unsigned long a, unsigned long b, unsigned long c) {
    stub_last_self = (uintptr_t)self;
    strncpy(stub_last_sel, sel, sizeof stub_last_sel - 1);
    if (!strcmp(sel, "characterAtIndex:")) { stub_last_arg = a; return 'O'; }
    if (!strcmp(sel, "getCharacters:range:")) { ((uint16_t *)a)[0] = 'O'; stub_last_loc = b; stub_last_len = c; return 0; }
    return 5;
}
