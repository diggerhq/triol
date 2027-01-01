/* L07 positive case: a custom zone, enumerated through its introspection, must report
 * exactly the blocks the program holds. Prints one line per fact; `zones PASS` last.
 * Original test, Apache-2.0. */
#include "common.h"

static int bad;
#define CHECK(c, ...) do { if (!(c)) { bad++; printf("zones FAIL %s:%d ", __func__, __LINE__); printf(__VA_ARGS__); printf("\n"); } } while (0)

/* Sizes cover nano (<=256), tiny (<=1008), small and large. Chosen to fit K02's guest
 * limits (32 map entries, 128 resident pages): at most 12 large blocks live at once. */
static const size_t sizes[] = {1, 16, 17, 100, 256, 257, 1008, 1009, 4096, 15000, 15361, 100000};
#define NS (sizeof sizes / sizeof sizes[0])
#define REPS 6
#define N (NS * REPS)

static void *blk[N];
static unsigned char seen[N];

struct tally { unsigned ranges, admin, region; size_t bytes; unsigned foreign; };

static void recorder(task_t task, void *ctx, unsigned type, vm_range_t *r, unsigned n) {
    (void)task;
    struct tally *t = ctx;
    for (unsigned i = 0; i < n; i++) {
        if (type == MALLOC_PTR_IN_USE_RANGE_TYPE) {
            unsigned k;
            for (k = 0; k < N; k++)
                if (blk[k] && (vm_address_t)blk[k] == r[i].address) break;
            if (k == N) t->foreign++;
            else seen[k]++;
            t->ranges++;
            t->bytes += r[i].size;
        } else if (type == MALLOC_ADMIN_REGION_RANGE_TYPE) t->admin++;
        else if (type == MALLOC_PTR_REGION_RANGE_TYPE) t->region++;
    }
}

static struct tally walk(malloc_zone_t *z, unsigned mask) {
    struct tally t = {0, 0, 0, 0, 0};
    for (unsigned k = 0; k < N; k++) seen[k] = 0;
    kern_return_t kr = z->introspect->enumerator(mach_task_self(), &t, mask, (vm_address_t)z, 0, recorder);
    CHECK(kr == KERN_SUCCESS, "enumerator kr=%d", kr);
    return t;
}

static void fill(unsigned char *p, size_t n, unsigned char v) {
    /* Whole block for small sizes; edges only for large ones (resident-page budget). */
    if (n <= 16384) { memset(p, v, n); return; }
    memset(p, v, 64);
    memset(p + n - 64, v, 64);
}

static int holds(const unsigned char *p, size_t n, unsigned char v) {
    size_t lim = n <= 16384 ? n : 64;
    for (size_t i = 0; i < lim; i++) if (p[i] != v) return 0;
    if (n > 16384) for (size_t i = n - 64; i < n; i++) if (p[i] != v) return 0;
    return 1;
}

static int zones_main(void) {
    unsigned before = 0;
    vm_address_t *list = 0;
    kern_return_t kr = malloc_get_all_zones(mach_task_self(), 0, &list, &before);
    CHECK(kr == KERN_SUCCESS, "get_all_zones kr=%d", kr);

    malloc_zone_t *z = malloc_create_zone(0, 0);
    CHECK(z != 0, "create_zone");
    malloc_set_zone_name(z, "L07Zone");
    unsigned after = 0;
    malloc_get_all_zones(mach_task_self(), 0, &list, &after);
    printf("zones count_delta=%u named=%s version_ok=%d\n", after - before,
           malloc_get_zone_name(z), z->version >= 9);
    CHECK(after == before + 1, "zone count %u -> %u", before, after);
    CHECK(strcmp(malloc_get_zone_name(z), "L07Zone") == 0, "name");

    /* Empty zone: no blocks in use. */
    struct tally t = walk(z, MALLOC_PTR_IN_USE_RANGE_TYPE);
    printf("zones empty in_use=%u\n", t.ranges);
    CHECK(t.ranges == 0, "empty zone reports %u blocks", t.ranges);

    size_t want = 0;
    for (unsigned k = 0; k < N; k++) {
        size_t n = sizes[k % NS];
        blk[k] = malloc_zone_malloc(z, n);
        CHECK(blk[k] != 0, "malloc %zu", n);
        CHECK(malloc_size(blk[k]) >= n, "malloc_size %zu < %zu", malloc_size(blk[k]), n);
        CHECK(malloc_zone_from_ptr(blk[k]) == z, "zone_from_ptr %u", k);
        fill(blk[k], n, (unsigned char)(k + 1));
    }
    unsigned live = 0;
    for (unsigned k = 0; k < N; k++) {
        if (k % 3 == 2) { malloc_zone_free(z, blk[k]); blk[k] = 0; continue; }
        live++;
        want += malloc_size(blk[k]);
    }
    for (unsigned k = 0; k < N; k++)
        if (blk[k]) CHECK(holds(blk[k], sizes[k % NS], (unsigned char)(k + 1)), "contents %u", k);

    t = walk(z, MALLOC_PTR_IN_USE_RANGE_TYPE);
    unsigned once = 1;
    for (unsigned k = 0; k < N; k++) if (blk[k] && seen[k] != 1) once = 0;
    printf("zones allocated=%u freed=%u live=%u in_use=%u foreign=%u each_once=%u\n",
           (unsigned)N, (unsigned)(N - live), live, t.ranges, t.foreign, once);
    CHECK(t.ranges == live && t.foreign == 0 && once, "enumeration");
    CHECK(t.bytes == want, "enumerated bytes %zu != sum of malloc_size %zu", t.bytes, want);

    t = walk(z, MALLOC_ADMIN_REGION_RANGE_TYPE | MALLOC_PTR_REGION_RANGE_TYPE);
    CHECK(t.ranges == 0 && t.admin > 0 && t.region > 0, "region walk in_use=%u admin=%u region=%u",
          t.ranges, t.admin, t.region);

    malloc_statistics_t st;
    malloc_zone_statistics(z, &st);
    printf("zones stats blocks_in_use=%u size_in_use_matches=%d\n", st.blocks_in_use,
           st.size_in_use == want);
    CHECK(st.blocks_in_use == live, "stats blocks %u", st.blocks_in_use);
    CHECK(st.size_in_use == want, "stats size %zu != %zu", st.size_in_use, want);
    CHECK(malloc_zone_check(z), "zone check");

    /* Default zone and malloc_size edge cases. */
    void *d = malloc(40);
    int local = 0;
    CHECK(malloc_zone_from_ptr(d) == malloc_default_zone(), "default zone owns malloc");
    CHECK(malloc_zone_from_ptr(&local) == 0, "stack pointer has no zone");
    printf("zones size null=%zu stack=%zu default_name=%s\n", malloc_size(0), malloc_size(&local),
           malloc_get_zone_name(malloc_default_zone()));
    CHECK(malloc_size(0) == 0 && malloc_size(&local) == 0, "malloc_size edge");
    free(d);

    /* good_size: monotone, at least the request, and what malloc then returns. */
    static const size_t gs[] = {0, 1, 16, 17, 100, 256, 257, 1008, 1009, 4096, 15000, 15361, 100000};
    printf("zones good_size");
    for (unsigned i = 0; i < sizeof gs / sizeof gs[0]; i++) {
        size_t g = malloc_good_size(gs[i]);
        printf(" %zu:%zu", gs[i], g);
        CHECK(g >= gs[i] && (i == 0 || g >= malloc_good_size(gs[i - 1])), "good_size %zu", gs[i]);
        if (gs[i]) {
            void *p = malloc(gs[i]);
            CHECK(malloc_size(p) == g, "malloc_size(malloc(%zu))=%zu good=%zu", gs[i], malloc_size(p), g);
            free(p);
        }
    }
    printf("\n");

    /* realloc keeps contents across class changes; calloc zeroes; memalign aligns. */
    unsigned char *r = malloc_zone_malloc(z, 8);
    for (unsigned i = 0; i < 8; i++) r[i] = (unsigned char)(0xa0 + i);
    static const size_t steps[] = {24, 300, 2000, 20000, 12};
    for (unsigned s = 0; s < 5; s++) {
        r = malloc_zone_realloc(z, r, steps[s]);
        CHECK(r && malloc_zone_from_ptr(r) == z, "realloc %zu", steps[s]);
        for (unsigned i = 0; i < 8; i++) CHECK(r[i] == 0xa0 + i, "realloc contents %zu", steps[s]);
    }
    malloc_zone_free(z, r);
    unsigned char *c = malloc_zone_calloc(z, 100, 30);
    unsigned zero = 1;
    for (unsigned i = 0; i < 3000; i++) if (c[i]) zero = 0;
    CHECK(zero, "calloc zero");
    malloc_zone_free(z, c);
    static const size_t al[] = {64, 4096, 65536};
    for (unsigned i = 0; i < 3; i++) {
        void *m = malloc_zone_memalign(z, al[i], 200);
        CHECK(m && ((vm_address_t)m & (al[i] - 1)) == 0 && malloc_size(m) >= 200, "memalign %zu", al[i]);
        malloc_zone_free(z, m);
    }
    void *bm[8];
    unsigned got = malloc_zone_batch_malloc(z, 48, bm, 8);
    CHECK(got > 0 && got <= 8, "batch_malloc %u", got);
    malloc_zone_batch_free(z, bm, got);
    printf("zones realloc calloc memalign batch ok=%d\n", bad == 0);

    /* Free everything: the enumerator must report an empty zone again. */
    for (unsigned k = 0; k < N; k++) if (blk[k]) { malloc_zone_free(z, blk[k]); blk[k] = 0; }
    t = walk(z, MALLOC_PTR_IN_USE_RANGE_TYPE);
    malloc_zone_statistics(z, &st);
    printf("zones drained in_use=%u blocks_in_use=%u\n", t.ranges, st.blocks_in_use);
    CHECK(t.ranges == 0 && st.blocks_in_use == 0 && st.size_in_use == 0, "drain");
    CHECK(malloc_zone_check(z), "zone check after drain");

    malloc_destroy_zone(z);
    unsigned last = 0;
    malloc_get_all_zones(mach_task_self(), 0, &list, &last);
    CHECK(last == before, "destroy_zone count %u", last);
    printf("zones %s\n", bad ? "FAIL" : "PASS");
    return bad ? 1 : 0;
}

int zones_entry(void) { return zones_main(); }
L07_MAIN(zones_main)
