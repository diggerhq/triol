/* L09 positive test: stack, global and heap blocks; captured __block variables; nested
 * blocks; copies and releases. Output is deterministic (no addresses) so the Mac and
 * the guest transcripts compare line by line. Original, Apache-2.0. */
#include "common.h"

typedef int (^IntFn)(int);
typedef void (^VoidFn)(void);

static IntFn global_square = ^(int x) { return x * x; };

/* Returns a heap block holding a __block counter the caller can only reach through it. */
static VoidFn make_counter(int **out) {
    __block int count = 100;
    VoidFn inc = Block_copy(^{ count++; });
    *out = &count; /* through the forwarding pointer: the heap copy after Block_copy */
    return inc;
}

static int test(void) {
    long base = live_allocations();

    /* 1. Global block: copy is the identity; release is a no-op. */
    IntFn g = Block_copy(global_square);
    printf("global kind=%s copy_same=%d value=%d\n", kind(global_square), g == global_square, g(7));
    Block_release(g);
    CHECK(live_allocations() == base);

    /* 2. Stack block with a captured const: copy moves it to the heap. */
    int k = 5;
    IntFn s = ^(int x) { return x + k; };
    IntFn h = Block_copy(s);
    IntFn h2 = Block_copy(h);
    printf("stack kind=%s heap kind=%s distinct=%d shared=%d value=%d,%d size=%lu\n", kind(s), kind(h),
           (void *)h != (void *)s, h2 == h, s(1), h(2), (unsigned long)Block_size((void *)h));
    CHECK(live_allocations() == base + 1);
    Block_release(h2);
    CHECK(h(3) == 8); /* still alive: one reference left */
    Block_release(h);
    CHECK(live_allocations() == base);

    /* 3. __block: after the copy, stack and heap block share one variable. */
    {
        __block int x = 1;
        VoidFn add = ^{ x += 100; };
        VoidFn hadd = Block_copy(add);
        x += 10;  /* through forwarding: the heap copy */
        hadd();   /* heap block */
        add();    /* stack block, same variable */
        printf("byref x=%d live_delta=%ld\n", x, live_allocations() - base);
        CHECK(x == 211);
        Block_release(hadd);
        CHECK(live_allocations() == base + 1); /* the variable outlives the block until scope exit */
    }
    CHECK(live_allocations() == base);

    /* 4. A heap block keeps its __block variable alive after the frame returns. */
    int *cp;
    VoidFn inc = make_counter(&cp);
    inc();
    inc();
    printf("escaped count=%d live_delta=%ld\n", *cp, live_allocations() - base);
    CHECK(*cp == 102);
    Block_release(inc);
    CHECK(live_allocations() == base);

    /* 5. Nested: an outer block captures an inner block and a __block total. */
    {
        __block int total = 0;
        IntFn inner = ^(int v) { total += v; return total; };
        IntFn outer = ^(int v) { return inner(v) + inner(v * 10); };
        IntFn ho = Block_copy(outer);
        int r1 = ho(1);
        int r2 = outer(2);
        printf("nested r1=%d r2=%d total=%d live_delta=%ld\n", r1, r2, total, live_allocations() - base);
        CHECK(r1 == 1 + 11 && r2 == 13 + 33 && total == 33);
        Block_release(ho);
        CHECK(live_allocations() == base + 1);
    }
    CHECK(live_allocations() == base);

    /* 6. Two heap blocks share one __block variable; it dies with the last of them. */
    {
        __block int shared = 0;
        VoidFn a = Block_copy(^{ shared += 1; });
        VoidFn b = Block_copy(^{ shared += 1000; });
        a();
        b();
        shared += 10000;
        Block_release(a);
        b();
        printf("shared=%d live_delta=%ld\n", shared, live_allocations() - base);
        CHECK(shared == 12001);
        Block_release(b);
    }
    CHECK(live_allocations() == base);

    /* 7. A large __block struct copied byte for byte. */
    {
        __block struct { char bytes[200]; int tail; } big;
        for (int i = 0; i < 200; i++)
            big.bytes[i] = (char)i;
        big.tail = 77;
        VoidFn touch = Block_copy(^{ big.tail += big.bytes[199]; });
        touch();
        int sum = 0;
        for (int i = 0; i < 200; i++)
            sum += (unsigned char)big.bytes[i];
        printf("big tail=%d sum=%d\n", big.tail, sum);
        CHECK(big.tail == 77 + 199 && sum == 19900);
        Block_release(touch);
    }
    CHECK(live_allocations() == base);

    /* 8. A heap block that copies a nested heap block of its own; tryRetain and signature. */
    {
        __block int depth = 0;
        VoidFn leaf = ^{ depth++; };
        VoidFn mid = ^{ VoidFn c = Block_copy(leaf); c(); c(); Block_release(c); };
        VoidFn hm = Block_copy(mid);
        hm();
        CHECK(_Block_tryRetain(hm) == 1);
        Block_release(hm);
        CHECK(_Block_isDeallocating(hm) == 0);
        printf("depth=%d sig=%d signature=%s stret=%d\n", depth, _Block_has_signature((void *)hm),
               _Block_signature((void *)hm), _Block_use_stret((void *)hm));
        CHECK(depth == 2);
        Block_release(hm);
    }
    CHECK(live_allocations() == base);

    printf("live_delta=%ld\n", live_allocations() - base);
    printf("blocks %s\n", failures ? "FAIL" : "PASS");
    return failures ? 1 : 0;
}

int blocks_entry(void) { return test(); }
L09_MAIN(blocks_entry)
