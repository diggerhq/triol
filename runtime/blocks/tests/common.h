/* Shared by the L09 tests: one source builds on the Mac (reference capture, see
 * vectors/mac-reference.md) and in the Tirol guest (harness/crt.c). Original, Apache-2.0. */
#ifndef L09_COMMON_H
#define L09_COMMON_H
#ifdef L09_GUEST
#include "Block_private.h"
#include "tinyio.h"
#define L09_MAIN(fn)
__attribute__((unused)) static long live_allocations(void) { return harness_live_allocations(); }
#else
#include <Block.h>
#include <malloc/malloc.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
/* Block_private.h is not in the SDK: the runtime entry points the tests call. */
extern void *_NSConcreteMallocBlock[32];
typedef struct {
    size_t size;
    void (*retain)(const void *);
    void (*release)(const void *);
    void (*destructInstance)(const void *);
} Block_callbacks_RR;
void _Block_use_RR2(const Block_callbacks_RR *callbacks);
size_t Block_size(void *block);
int _Block_has_signature(void *block);
const char *_Block_signature(void *block);
int _Block_use_stret(void *block);
int _Block_tryRetain(const void *block);
int _Block_isDeallocating(const void *block);
#define L09_MAIN(fn) int main(void) { int r = fn(); fflush(stdout); return r; }
__attribute__((unused)) static long live_allocations(void) {
    malloc_statistics_t st;
    malloc_zone_statistics(NULL, &st);
    return (long)st.blocks_in_use;
}
#endif

static int failures;
#define CHECK(c)                                                              \
    do {                                                                      \
        if (!(c)) {                                                           \
            failures++;                                                       \
            printf("FAIL line %d: %s\n", __LINE__, #c);                       \
        }                                                                     \
    } while (0)

__attribute__((unused)) static const char *kind(const void *b) {
    void *isa = *(void *const *)b;
    if (isa == (void *)_NSConcreteStackBlock) return "stack";
    if (isa == (void *)_NSConcreteGlobalBlock) return "global";
    if (isa == (void *)_NSConcreteMallocBlock) return "malloc";
    return "other";
}
#endif
