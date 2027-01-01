// SPDX-License-Identifier: Apache-2.0
#import "Foundation.h"
extern void *realloc(void *, NSUInteger);
extern void free(void *);
extern NSUInteger strlen(const char *);
extern void *memcpy(void *, const void *, NSUInteger);
extern void *memmove(void *, const void *, NSUInteger);
extern int memcmp(const void *, const void *, NSUInteger);
_Noreturn void tirol_foundation_unsupported(const char *reason);

static inline void *resize(void *old, NSUInteger count, NSUInteger width) {
    if (count > 0x7fffffffUL / width)
        tirol_foundation_unsupported("ns_size");
    void *p = realloc(old, count * width);
    if (!p && count) tirol_foundation_unsupported("ns_alloc");
    return p;
}
