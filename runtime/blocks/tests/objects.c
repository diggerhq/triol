/* L09 positive test: captured objects and the ARC interaction hooks (_Block_use_RR2).
 * Objects are C structs marked __attribute__((NSObject)), so the compiler emits the same
 * BLOCK_FIELD_IS_OBJECT helpers it does for Objective-C ids. The hooks count retains,
 * releases and destructInstance calls. Original, Apache-2.0. */
#include "common.h"

struct obj { int refs; int id; };
typedef struct obj *__attribute__((NSObject)) Obj;
typedef int (^IntFn)(void);

static int retains, releases, destructs;
static void retain_cb(const void *p) { retains++; ((struct obj *)p)->refs++; }
static void release_cb(const void *p) { releases++; ((struct obj *)p)->refs--; }
static void destruct_cb(const void *p) { (void)p; destructs++; }

static int test(void) {
    static const Block_callbacks_RR cb = { sizeof(Block_callbacks_RR), retain_cb, release_cb, destruct_cb };
    _Block_use_RR2(&cb);
    long base = live_allocations();
    struct obj o1 = { 1, 41 }, o2 = { 1, 42 };
    Obj a = &o1, b = &o2;

    /* 1. A captured object is retained by the copy and released with it. */
    IntFn s = ^{ return a->id; };
    IntFn h = Block_copy(s);
    printf("copy retains=%d refs=%d value=%d\n", retains, o1.refs, h());
    CHECK(retains == 1 && o1.refs == 2);
    IntFn h2 = Block_copy(h); /* shares the heap block: no second retain */
    CHECK(retains == 1);
    Block_release(h2);
    Block_release(h);
    printf("release releases=%d refs=%d destructs=%d\n", releases, o1.refs, destructs);
    CHECK(releases == 1 && o1.refs == 1 && destructs == 1);

    /* 2. A block capturing a block capturing an object: both copies, one retain each. */
    IntFn inner = ^{ return b->id; };
    IntFn outer = ^{ return inner() + a->id; };
    IntFn ho = Block_copy(outer);
    printf("nested value=%d retains=%d o1=%d o2=%d live_delta=%ld\n", ho(), retains, o1.refs, o2.refs,
           live_allocations() - base);
    CHECK(o1.refs == 2 && o2.refs == 2 && live_allocations() == base + 2);
    Block_release(ho);
    CHECK(o1.refs == 1 && o2.refs == 1 && destructs == 3);

    /* 3. A __block object (non-ARC): the variable moves, its value is not retained. */
    {
        __block Obj slot = a;
        IntFn hs = Block_copy(^{ return slot->id; });
        slot = b; /* seen by the heap block through forwarding */
        printf("byref_object value=%d retains=%d o1=%d o2=%d\n", hs(), retains, o1.refs, o2.refs);
        CHECK(hs() == 42 && o1.refs == 1 && o2.refs == 1);
        Block_release(hs);
    }
    CHECK(live_allocations() == base);
    printf("totals retains=%d releases=%d destructs=%d live_delta=%ld\n", retains, releases, destructs,
           live_allocations() - base);
    CHECK(retains == releases);
    printf("objects %s\n", failures ? "FAIL" : "PASS");
    return failures ? 1 : 0;
}

int objects_entry(void) { return test(); }
L09_MAIN(objects_entry)
