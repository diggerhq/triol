// SPDX-License-Identifier: Apache-2.0
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "Block.h"

#define CHECK(test) do { if (!(test)) { puts("FAIL " #test); exit(1); } } while (0)
typedef int (^Fn)(void);
extern void *_NSConcreteMallocBlock[];
extern const char *_Block_signature(void *);

enum { HEAP = 1u << 24, HELPERS = 1u << 25, GLOBAL = 1u << 28, SIG = 1u << 30 };
struct Header {
    void *isa;
    uint32_t flags, reserved;
    void (*invoke)(void);
    const unsigned long *descriptor;
};
_Static_assert(sizeof(struct Header) == 32, "LP64 block header");

// Read the live compiler object by representation, without aliasing its type.
// Each fixture has either no captures or one pointer-sized capture.
static void inspect(Fn fn, void *isa, unsigned flags, size_t size) {
    struct Header h;
    memcpy(&h, (const void *)fn, sizeof h);
    CHECK(h.isa == isa && h.invoke && h.descriptor);
    CHECK(h.reserved == 0 && h.flags == (flags | SIG));
    unsigned long desc[2];
    memcpy(desc, h.descriptor, sizeof desc);
    CHECK(desc[0] == 0 && desc[1] == size);
    if (flags & HELPERS) {
        void (*pair[2])(void);
        memcpy(pair, h.descriptor + 2, sizeof pair);
        CHECK(pair[0] && pair[1]);
    }
    const char *sig = _Block_signature(fn);
    CHECK(sig && strcmp(sig, "i8@?0") == 0);
}

// Only the runtime translation unit redirects allocation here.
static int live;
void *count_malloc(size_t n) {
    void *p = malloc(n);
    CHECK(p);
    ++live;
    return p;
}
void count_free(void *p) {
    CHECK(p && live > 0);
    --live;
    free(p);
}

static Fn global = ^{ return 42; };
static void layouts(long input) {
    inspect(global, _NSConcreteGlobalBlock, GLOBAL, 32);
    CHECK(Block_copy(global) == global);
    Block_release(global);
    CHECK(global() == 42 && live == 0);

    Fn s = ^{ return (int)input; };
    inspect(s, _NSConcreteStackBlock, 0, 40);
    Fn h = Block_copy(s);
    CHECK(h && h != s && live == 1);
    inspect(h, _NSConcreteMallocBlock, HEAP | 2, 40);
    Fn again = Block_copy(h);
    CHECK(again == h && live == 1);
    inspect(h, _NSConcreteMallocBlock, HEAP | 4, 40);
    Block_release(h);
    CHECK(live == 1 && again() == 37);
    inspect(again, _NSConcreteMallocBlock, HEAP | 2, 40);
    Block_release(again);
    Block_release(s);
    CHECK(live == 0 && s() == 37);
}

typedef void *Object __attribute__((NSObject));
static int token = 19, retains, releases;
static void retain(const void *p) { CHECK(p == &token); ++retains; }
static void release(const void *p) { CHECK(p == &token); ++releases; }
struct Callbacks {
    size_t size;
    void (*retain)(const void *);
    void (*release)(const void *);
    void (*destruct)(const void *);
};
extern void _Block_use_RR2(const struct Callbacks *);

static void objects(Object obj) {
    const struct Callbacks hooks = {sizeof hooks, retain, release, NULL};
    _Block_use_RR2(&hooks);
    Fn s = ^{ return *(int *)obj; };
    CHECK(!retains && !releases);
    Fn h = Block_copy(s);
    CHECK(retains == 1 && releases == 0);
    inspect(s, _NSConcreteStackBlock, HELPERS, 40);
    inspect(h, _NSConcreteMallocBlock, HEAP | HELPERS | 2, 40);
    Fn second = Block_copy(h);
    Block_release(h);
    CHECK(retains == 1 && releases == 0 && second() == 19);
    Block_release(second);
    CHECK(retains == 1 && releases == 1 && live == 0);
}

static Fn nested(int n) {
    Fn inner = ^{ return n + 1; };
    return Block_copy(^{ return inner() * 2; });
}

// Observe Clang's own non-ARC __block Block keep/destroy calls. Forward
// both to L09 unchanged (BLOCK_BYREF_CALLER | BLOCK_FIELD_IS_BLOCK).
static int keeps, destroys;
void __real__Block_object_assign(void *, const void *, int);
void __real__Block_object_dispose(const void *, int);
void __wrap__Block_object_assign(void *dst, const void *src, int flags) {
    if (flags == (128 | 7)) ++keeps;
    __real__Block_object_assign(dst, src, flags);
}
void __wrap__Block_object_dispose(const void *src, int flags) {
    if (flags == (128 | 7)) ++destroys;
    __real__Block_object_dispose(src, flags);
}

static Fn shared(void) {
    __block Fn value = global;
    Fn read = ^{ return value(); };
    Fn a = Block_copy(read);
    Fn b = Block_copy(read);
    CHECK(keeps == 1 && destroys == 0 && live == 3);
    CHECK(a() == 42);
    value = ^{ return 7; };
    CHECK(a() == 7 && b() == 7);
    Block_release(a);
    CHECK(live == 2 && destroys == 0);
    return b;
}

static Fn counter(int initial) {
    __block int n = initial;
    Fn bump = ^{ return ++n; };
    Fn heap = Block_copy(bump);
    CHECK(heap() == initial + 1 && n == initial + 1);
    n += 10;
    CHECK(bump() == initial + 12);
    return heap;
}

int main(void) {
    layouts(37);
    objects(&token);
    Fn outer = nested(10);
    CHECK(live == 2 && outer() == 22);
    Block_release(outer);
    CHECK(live == 0);
    Fn last = shared();
    CHECK(live == 2 && destroys == 0 && last() == 7);
    Block_release(last);
    if (live || destroys != 1) {
        printf("FAIL byref live=%d destroys=%d\n", live, destroys);
        return 1;
    }
    Fn bump = counter(3);
    CHECK(bump() == 16);
    Block_release(bump);
    CHECK(live == 0);
    puts("PASS layouts refs objects nested byref");
}
