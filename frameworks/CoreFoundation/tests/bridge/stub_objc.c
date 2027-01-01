/* Test configuration only: recording objc runtime stand-in for R01.
 * Under -fobjc-runtime=macosx a SEL is the selector's C string. objc_msgSend
 * returns 5 for length/count, 'O' for characterAtIndex:, and writes 'O' for
 * getCharacters:range: (NSRange arrives as two integer registers on x86_64
 * and arm64). A fake class is { isa (its metaclass), name }. */
#include <stdarg.h>
#include <stdint.h>
#include <string.h>
struct fake_class { struct fake_class *isa; const char *name; };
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
void *object_getClass(void *obj) { return obj ? *(void **)obj : 0; }
const char *class_getName(void *cls) { return cls ? ((struct fake_class *)cls)->name : 0; }
_Bool _objc_isTaggedPointer(const void *p) { return (intptr_t)p < 0; }
_Bool _objc_taggedPointersEnabled(void) { return 1; }
