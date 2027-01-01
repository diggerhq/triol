/* Tirol scalable zone (L07): tiny and small racks plus large allocations.
 * Original design, Apache-2.0.
 *
 * A rack owns regions obtained with mach_vm_allocate. Each region starts with two
 * bitmaps, one bit per quantum: `start` marks the first quantum of every block, free or
 * in use, and `used` marks blocks in use. A block runs to the next start bit (or the
 * region end). Free blocks are always coalesced with free neighbours and sit on a
 * doubly linked free list, the node stored in the block itself, binned by size. Every
 * free() is validated against the bitmaps before anything is written, so a pointer
 * from another zone, an interior pointer or a double free is reported, never trusted.
 * Large blocks (> SMALL_MAX) are whole VM allocations recorded in a table.
 *
 * Concurrency: one spin lock per zone guards all of its state. */
#include "internal.h"

#define NBINS 64
#define MAX_REGIONS 64

typedef struct fnode {
    struct fnode *next, *prev;
} fnode_t;

typedef struct rack {
    unsigned shift, maxq, nq, meta_q, tag, nregions;
    size_t region_size;
    vm_address_t regions[MAX_REGIONS];
    fnode_t *bins[NBINS];
} rack_t;

typedef struct large_ent {
    vm_address_t addr;
    vm_size_t size;
} large_ent_t;

typedef struct szone {
    malloc_zone_t basic; /* must stay first */
    mlock_t lock;
    rack_t tiny, small;
    large_ent_t *large;
    unsigned nlarge, large_cap;
    malloc_statistics_t stats;
    char name[96];
} szone_t;

static malloc_introspection_t sz_introspect;

/* ---------------------------------------------------------------- bitmaps */

static inline uint64_t *bm_start(const rack_t *r, vm_address_t base) { (void)r; return (uint64_t *)base; }
static inline uint64_t *bm_used(const rack_t *r, vm_address_t base) { return (uint64_t *)base + r->nq / 64; }
static inline int bit(const uint64_t *m, unsigned i) { return (m[i >> 6] >> (i & 63)) & 1; }
static inline void bset(uint64_t *m, unsigned i) { m[i >> 6] |= 1ULL << (i & 63); }
static inline void bclr(uint64_t *m, unsigned i) { m[i >> 6] &= ~(1ULL << (i & 63)); }

/* First set bit at index >= from, or limit. */
static unsigned next_set(const uint64_t *m, unsigned from, unsigned limit) {
    if (from >= limit)
        return limit;
    unsigned w = from >> 6;
    uint64_t v = m[w] & (~0ULL << (from & 63));
    for (;;) {
        if (v) {
            unsigned i = (w << 6) + (unsigned)__builtin_ctzll(v);
            return i < limit ? i : limit;
        }
        if (++w >= (limit + 63) >> 6)
            return limit;
        v = m[w];
    }
}

/* Last set bit at index < before and >= floor, or (unsigned)-1. */
__attribute__((unused)) static unsigned prev_set(const uint64_t *m, unsigned before, unsigned floor) {
    if (before <= floor)
        return (unsigned)-1;
    unsigned i = before - 1, w = i >> 6;
    uint64_t v = m[w] & (~0ULL >> (63 - (i & 63)));
    for (;;) {
        if (v) {
            unsigned j = (w << 6) + 63 - (unsigned)__builtin_clzll(v);
            return j >= floor ? j : (unsigned)-1;
        }
        if (w == 0 || ((w - 1) << 6) + 63 < floor)
            return (unsigned)-1;
        v = m[--w];
    }
}

static inline unsigned blk_q(const rack_t *r, vm_address_t base, unsigned i) {
    return next_set(bm_start(r, base), i + 1, r->nq) - i;
}

/* ---------------------------------------------------------------- free lists */

static inline unsigned bin_of(unsigned q) { return (q > NBINS ? NBINS : q) - 1; }

static void fl_insert(rack_t *r, vm_address_t base, unsigned i, unsigned q) {
    fnode_t *n = (fnode_t *)(base + ((size_t)i << r->shift));
    unsigned b = bin_of(q);
    n->prev = NULL;
    n->next = r->bins[b];
    if (n->next)
        n->next->prev = n;
    r->bins[b] = n;
}

static void fl_remove(rack_t *r, vm_address_t base, unsigned i, unsigned q) {
    fnode_t *n = (fnode_t *)(base + ((size_t)i << r->shift));
    if (n->prev)
        n->prev->next = n->next;
    else
        r->bins[bin_of(q)] = n->next;
    if (n->next)
        n->next->prev = n->prev;
}

/* Block [i, i+q) has its start bit set and used bit clear: merge with free neighbours
 * and put it on a free list. */
static void release_block(rack_t *r, vm_address_t base, unsigned i) {
    uint64_t *st = bm_start(r, base), *us = bm_used(r, base);
    unsigned q = blk_q(r, base, i);
#ifndef L07_MUTANT_NO_COALESCE
    unsigned n = i + q;
    if (n < r->nq && !bit(us, n)) {
        unsigned nq = blk_q(r, base, n);
        fl_remove(r, base, n, nq);
        bclr(st, n);
        q += nq;
    }
    unsigned p = prev_set(st, i, r->meta_q);
    if (p != (unsigned)-1 && !bit(us, p)) {
        fl_remove(r, base, p, i - p);
        bclr(st, i);
        q += i - p;
        i = p;
    }
#else
    (void)st;
    (void)us;
#endif
    fl_insert(r, base, i, q);
}

/* ---------------------------------------------------------------- racks */

static void rack_init(rack_t *r, unsigned shift, size_t max, size_t region_size, unsigned tag) {
    r->shift = shift;
    r->maxq = (unsigned)(max >> shift);
    r->region_size = region_size;
    r->nq = (unsigned)(region_size >> shift);
    r->meta_q = (unsigned)(round_up(2 * (size_t)r->nq / 8, PAGE) >> shift);
    r->tag = tag;
}

static int rack_grow(szone_t *z, rack_t *r) {
    if (r->nregions == MAX_REGIONS)
        return 0;
    void *m = mvm_alloc(r->region_size, r->tag);
    if (!m)
        return 0;
    vm_address_t base = (vm_address_t)m;
    r->regions[r->nregions++] = base;
    bset(bm_start(r, base), r->meta_q);
    fl_insert(r, base, r->meta_q, r->nq - r->meta_q);
    z->stats.size_allocated += r->region_size;
    return 1;
}

/* Region index holding p, or -1. */
static int rack_find(const rack_t *r, vm_address_t p) {
    for (unsigned k = 0; k < r->nregions; k++)
        if (p >= r->regions[k] && p - r->regions[k] < r->region_size)
            return (int)k;
    return -1;
}

/* Take a free block of at least q quanta; returns its region base and index. */
static int rack_take(szone_t *z, rack_t *r, unsigned q, vm_address_t *base_out, unsigned *i_out) {
    for (int attempt = 0; attempt < 2; attempt++) {
        for (unsigned b = bin_of(q); b < NBINS; b++) {
            for (fnode_t *n = r->bins[b]; n; n = n->next) {
                vm_address_t a = (vm_address_t)n;
                int k = rack_find(r, a);
                vm_address_t base = r->regions[k];
                unsigned i = (unsigned)((a - base) >> r->shift);
                unsigned s = blk_q(r, base, i);
                if (s < q)
                    continue;
                fl_remove(r, base, i, s);
                if (s > q) {
                    bset(bm_start(r, base), i + q);
                    fl_insert(r, base, i + q, s - q);
                }
                bset(bm_used(r, base), i);
                *base_out = base;
                *i_out = i;
                return 1;
            }
        }
        if (!rack_grow(z, r))
            return 0;
    }
    return 0;
}

static void note_alloc(szone_t *z, size_t bytes) {
    z->stats.blocks_in_use++;
    z->stats.size_in_use += bytes;
    if (z->stats.size_in_use > z->stats.max_size_in_use)
        z->stats.max_size_in_use = z->stats.size_in_use;
}

static void note_free(szone_t *z, size_t bytes) {
#ifndef L07_MUTANT_STATS
    z->stats.blocks_in_use--;
#endif
    z->stats.size_in_use -= bytes;
}

/* Allocate size bytes aligned to `align` (a power of two >= the quantum) from r. */
static void *rack_alloc(szone_t *z, rack_t *r, size_t size, size_t align) {
    unsigned q = (unsigned)(round_up(size ? size : 1, 1UL << r->shift) >> r->shift);
    unsigned aq = (unsigned)(align >> r->shift);
    unsigned want = q + (aq > 1 ? aq - 1 : 0);
    vm_address_t base;
    unsigned i;
    if (!rack_take(z, r, want, &base, &i))
        return NULL;
    uint64_t *st = bm_start(r, base), *us = bm_used(r, base);
    if (aq > 1) {
        unsigned s = blk_q(r, base, i);
        vm_address_t a = round_up(base + ((size_t)i << r->shift), align);
        unsigned j = (unsigned)((a - base) >> r->shift);
        if (j != i) { /* give back the head */
            bset(st, j);
            bset(us, j);
            bclr(us, i);
            release_block(r, base, i);
        }
        if (j + q < i + s) { /* and the tail */
            bset(st, j + q);
            release_block(r, base, j + q);
        }
        i = j;
    }
    note_alloc(z, (size_t)q << r->shift);
    return (void *)(base + ((size_t)i << r->shift));
}

/* Size of the in-use block at p, or 0 if p is not the start of one. */
static size_t rack_size(const rack_t *r, vm_address_t p) {
    int k = rack_find(r, p);
    if (k < 0)
        return 0;
    vm_address_t base = r->regions[k];
    if ((p - base) & ((1UL << r->shift) - 1))
        return 0;
    unsigned i = (unsigned)((p - base) >> r->shift);
    if (i < r->meta_q || !bit(bm_start(r, base), i) || !bit(bm_used(r, base), i))
        return 0;
    size_t s = (size_t)blk_q(r, base, i) << r->shift;
#ifdef L07_MUTANT_SIZE_REQUEST
    if (r->shift == TINY_SHIFT && s > 16)
        s -= 16;
#endif
    return s;
}

static int rack_free(szone_t *z, rack_t *r, vm_address_t p) {
    if (!rack_size(r, p))
        return 0;
    vm_address_t base = r->regions[rack_find(r, p)];
    unsigned i = (unsigned)((p - base) >> r->shift);
    note_free(z, (size_t)blk_q(r, base, i) << r->shift);
    bclr(bm_used(r, base), i);
    release_block(r, base, i);
    return 1;
}

/* ---------------------------------------------------------------- large */

static int large_find(const szone_t *z, vm_address_t p) {
    for (unsigned k = 0; k < z->nlarge; k++)
        if (z->large[k].addr == p)
            return (int)k;
    return -1;
}

static void *large_alloc(szone_t *z, size_t size, size_t align) {
    if (z->nlarge == z->large_cap) {
        unsigned cap = z->large_cap ? z->large_cap * 2 : (unsigned)(PAGE / sizeof(large_ent_t));
        large_ent_t *t = mvm_alloc(cap * sizeof(large_ent_t), VM_MEMORY_MALLOC);
        if (!t)
            return NULL;
        if (z->large) {
            mcopy(t, z->large, z->nlarge * sizeof(large_ent_t));
            mvm_free(z->large, z->large_cap * sizeof(large_ent_t));
        }
        z->large = t;
        z->large_cap = cap;
    }
    size_t len = round_up(size, PAGE);
    if (len < size)
        return NULL;
    size_t extra = align > PAGE ? align : 0;
    vm_address_t a = (vm_address_t)mvm_alloc(len + extra, VM_MEMORY_MALLOC_LARGE);
    if (!a)
        return NULL;
    if (extra) {
        vm_address_t b = round_up(a, align);
        if (b > a)
            mvm_free((void *)a, b - a);
        if (b + len < a + len + extra)
            mvm_free((void *)(b + len), a + len + extra - (b + len));
        a = b;
    }
    z->large[z->nlarge].addr = a;
    z->large[z->nlarge].size = len;
    z->nlarge++;
    z->stats.size_allocated += len;
    note_alloc(z, len);
    return (void *)a;
}

/* ---------------------------------------------------------------- zone entry points */

static void *sz_memalign_locked(szone_t *z, size_t align, size_t size) {
    if (size <= TINY_MAX && size + align <= TINY_MAX + 16)
        return rack_alloc(z, &z->tiny, size, align < 16 ? 16 : align);
    if (size <= SMALL_MAX && size + align <= SMALL_MAX + 512)
        return rack_alloc(z, &z->small, size, align < 512 ? 512 : align);
    return large_alloc(z, size ? size : 1, align);
}

static void *sz_malloc(malloc_zone_t *zone, size_t size) {
    szone_t *z = (szone_t *)zone;
    mlock(&z->lock);
    void *p = sz_memalign_locked(z, 16, size);
    munlock(&z->lock);
    if (!p)
        malloc_set_enomem();
    return p;
}

static void *sz_calloc(malloc_zone_t *zone, size_t n, size_t size) {
    size_t total;
    if (__builtin_mul_overflow(n, size, &total)) {
        malloc_set_enomem();
        return NULL;
    }
    void *p = sz_malloc(zone, total);
    if (p)
        mzero(p, zone->size(zone, p));
    return p;
}

static void *sz_memalign(malloc_zone_t *zone, size_t align, size_t size) {
    szone_t *z = (szone_t *)zone;
    if (align < 16)
        align = 16;
    if (align & (align - 1))
        return NULL;
    mlock(&z->lock);
    void *p = sz_memalign_locked(z, align, size);
    munlock(&z->lock);
    if (!p)
        malloc_set_enomem();
    return p;
}

static void *sz_valloc(malloc_zone_t *zone, size_t size) {
    szone_t *z = (szone_t *)zone;
    mlock(&z->lock);
    void *p = large_alloc(z, size ? size : 1, PAGE);
    munlock(&z->lock);
    if (!p)
        malloc_set_enomem();
    return p;
}

static size_t sz_size_locked(szone_t *z, const void *ptr) {
    vm_address_t p = (vm_address_t)ptr;
    size_t s = rack_size(&z->tiny, p);
    if (!s)
        s = rack_size(&z->small, p);
    if (!s) {
        int k = large_find(z, p);
        if (k >= 0)
            s = z->large[k].size;
    }
    return s;
}

static size_t sz_size(malloc_zone_t *zone, const void *ptr) {
    szone_t *z = (szone_t *)zone;
    mlock(&z->lock);
    size_t s = sz_size_locked(z, ptr);
    munlock(&z->lock);
    return s;
}

static void sz_free(malloc_zone_t *zone, void *ptr) {
    szone_t *z = (szone_t *)zone;
    vm_address_t p = (vm_address_t)ptr;
    if (!ptr)
        return;
    mlock(&z->lock);
    int ok = rack_free(z, &z->tiny, p) || rack_free(z, &z->small, p);
    if (!ok) {
        int k = large_find(z, p);
        if (k >= 0) {
            size_t len = z->large[k].size;
            z->large[k] = z->large[--z->nlarge];
            z->stats.size_allocated -= len;
            note_free(z, len);
            mvm_free(ptr, len);
            ok = 1;
        }
    }
    munlock(&z->lock);
#ifdef L07_MUTANT_NO_OWNER_CHECK
    ok = 1;
#endif
    if (!ok)
        malloc_report_free_error(zone, ptr);
}

static void sz_free_definite_size(malloc_zone_t *zone, void *ptr, size_t size) {
    (void)size;
    sz_free(zone, ptr);
}

static void sz_destroy(malloc_zone_t *zone) {
    szone_t *z = (szone_t *)zone;
    rack_t *racks[2] = {&z->tiny, &z->small};
    for (int k = 0; k < 2; k++)
        for (unsigned j = 0; j < racks[k]->nregions; j++)
            mvm_free((void *)racks[k]->regions[j], racks[k]->region_size);
    for (unsigned j = 0; j < z->nlarge; j++)
        mvm_free((void *)z->large[j].addr, z->large[j].size);
    if (z->large)
        mvm_free(z->large, z->large_cap * sizeof(large_ent_t));
    mvm_free(z, round_up(sizeof(szone_t), PAGE));
}

static size_t sz_pressure_relief(malloc_zone_t *zone, size_t goal) {
    (void)zone;
    (void)goal;
    return 0; /* Tirol keeps empty regions; nothing is returned early. */
}

static boolean_t sz_claimed_address(malloc_zone_t *zone, void *ptr) {
    szone_t *z = (szone_t *)zone;
    vm_address_t p = (vm_address_t)ptr;
    mlock(&z->lock);
    int r = rack_find(&z->tiny, p) >= 0 || rack_find(&z->small, p) >= 0;
    for (unsigned k = 0; !r && k < z->nlarge; k++)
        r = p >= z->large[k].addr && p - z->large[k].addr < z->large[k].size;
    munlock(&z->lock);
    return r;
}

static void sz_try_free_default(malloc_zone_t *zone, void *ptr) { sz_free(zone, ptr); }

/* ---------------------------------------------------------------- introspection */

static size_t sz_good_size(malloc_zone_t *zone, size_t size) {
    (void)zone;
    if (size <= TINY_MAX) {
#ifdef L07_MUTANT_GOOD_SIZE
        return size ? round_up(size, 8) : 16;
#endif
        return size ? round_up(size, 16) : 16;
    }
    if (size <= SMALL_MAX)
        return round_up(size, 512);
    size_t r = round_up(size, PAGE);
    return r < size ? size : r;
}

static void rack_enumerate(task_t task, const rack_t *r, unsigned mask, memory_reader_t *reader,
                           rbatch_t *b, kern_return_t *err) {
    size_t meta = (size_t)r->meta_q << r->shift;
    for (unsigned k = 0; k < r->nregions && !*err; k++) {
        vm_address_t base = r->regions[k];
        if (mask & MALLOC_PTR_REGION_RANGE_TYPE)
            rb_add(b, MALLOC_PTR_REGION_RANGE_TYPE, base, r->region_size);
        if (mask & MALLOC_ADMIN_REGION_RANGE_TYPE)
            rb_add(b, MALLOC_ADMIN_REGION_RANGE_TYPE, base, meta);
        if (!(mask & MALLOC_PTR_IN_USE_RANGE_TYPE))
            continue;
        void *local;
        if ((*err = reader(task, base, meta, &local)))
            return;
        const uint64_t *st = local, *us = (const uint64_t *)local + r->nq / 64;
        unsigned last = (unsigned)-1;
#ifdef L07_MUTANT_ENUM_SKIP_LAST
        for (unsigned i = r->meta_q; i < r->nq; i = next_set(st, i + 1, r->nq))
            if (bit(us, i))
                last = i;
#endif
        for (unsigned i = r->meta_q; i < r->nq;) {
            unsigned j = next_set(st, i + 1, r->nq);
            if (bit(us, i) && i != last)
                rb_add(b, MALLOC_PTR_IN_USE_RANGE_TYPE, base + ((size_t)i << r->shift),
                       (size_t)(j - i) << r->shift);
            i = j;
        }
    }
}

static kern_return_t sz_enumerator(task_t task, void *ctx, unsigned mask, vm_address_t zaddr,
                                   memory_reader_t reader, vm_range_recorder_t recorder) {
    if (!reader)
        reader = malloc_local_reader;
    void *local;
    kern_return_t err = reader(task, zaddr, sizeof(szone_t), &local);
    if (err)
        return err;
    szone_t z; /* private copy: the reader may reuse its buffer */
    mcopy(&z, local, sizeof z);
    rbatch_t b;
    rb_init(&b, task, ctx, recorder);
    if (mask & MALLOC_ADMIN_REGION_RANGE_TYPE)
        rb_add(&b, MALLOC_ADMIN_REGION_RANGE_TYPE, zaddr, round_up(sizeof(szone_t), PAGE));
    rack_enumerate(task, &z.tiny, mask, reader, &b, &err);
    if (!err)
        rack_enumerate(task, &z.small, mask, reader, &b, &err);
    if (!err && z.nlarge) {
        if (mask & MALLOC_ADMIN_REGION_RANGE_TYPE)
            rb_add(&b, MALLOC_ADMIN_REGION_RANGE_TYPE, (vm_address_t)z.large,
                   z.large_cap * sizeof(large_ent_t));
        err = reader(task, (vm_address_t)z.large, z.nlarge * sizeof(large_ent_t), &local);
        for (unsigned k = 0; !err && k < z.nlarge; k++) {
            large_ent_t e = ((large_ent_t *)local)[k];
            if (mask & MALLOC_PTR_REGION_RANGE_TYPE)
                rb_add(&b, MALLOC_PTR_REGION_RANGE_TYPE, e.addr, e.size);
            if (mask & MALLOC_PTR_IN_USE_RANGE_TYPE)
                rb_add(&b, MALLOC_PTR_IN_USE_RANGE_TYPE, e.addr, e.size);
        }
    }
    rb_flush(&b);
    return err;
}

/* Walk every region and check the invariants the allocator relies on. */
static int rack_check(const rack_t *r, size_t *used_bytes, unsigned *used_blocks) {
    unsigned nfree = 0, listed = 0;
    for (unsigned k = 0; k < r->nregions; k++) {
        vm_address_t base = r->regions[k];
        const uint64_t *st = bm_start(r, base), *us = bm_used(r, base);
        if (!bit(st, r->meta_q))
            return 0;
        int prev_free = 0;
        for (unsigned i = r->meta_q; i < r->nq;) {
            unsigned j = next_set(st, i + 1, r->nq);
            if (bit(us, i)) {
                if (j - i > r->maxq)
                    return 0;
                *used_bytes += (size_t)(j - i) << r->shift;
                ++*used_blocks;
                prev_free = 0;
            } else {
                if (prev_free)
                    return 0; /* two adjacent free blocks: coalescing broke */
                prev_free = 1;
                nfree++;
            }
            for (unsigned x = i + 1; x < j; x++)
                if (bit(us, x))
                    return 0;
            i = j;
        }
    }
    for (unsigned b = 0; b < NBINS; b++)
        for (const fnode_t *n = r->bins[b]; n; n = n->next) {
            int k = rack_find(r, (vm_address_t)n);
            if (k < 0)
                return 0;
            vm_address_t base = r->regions[k];
            unsigned i = (unsigned)(((vm_address_t)n - base) >> r->shift);
            if (!bit(bm_start(r, base), i) || bit(bm_used(r, base), i) ||
                bin_of(blk_q(r, base, i)) != b)
                return 0;
            if (++listed > nfree)
                return 0;
        }
    return listed == nfree;
}

static boolean_t sz_check(malloc_zone_t *zone) {
    szone_t *z = (szone_t *)zone;
    size_t bytes = 0;
    unsigned blocks = 0;
    mlock(&z->lock);
    int ok = rack_check(&z->tiny, &bytes, &blocks) && rack_check(&z->small, &bytes, &blocks);
    for (unsigned k = 0; k < z->nlarge; k++) {
        bytes += z->large[k].size;
        blocks++;
    }
    ok = ok && bytes == z->stats.size_in_use && blocks == z->stats.blocks_in_use;
    munlock(&z->lock);
    return ok;
}

static void sz_statistics(malloc_zone_t *zone, malloc_statistics_t *s) {
    szone_t *z = (szone_t *)zone;
    mlock(&z->lock);
    *s = z->stats;
    munlock(&z->lock);
}

static void sz_task_statistics(task_t task, vm_address_t zaddr, memory_reader_t reader,
                               malloc_statistics_t *s) {
    void *local;
    if (!reader)
        reader = malloc_local_reader;
    if (reader(task, zaddr, sizeof(szone_t), &local) == KERN_SUCCESS)
        *s = ((szone_t *)local)->stats;
}

static void sz_force_lock(malloc_zone_t *zone) { mlock(&((szone_t *)zone)->lock); }
static void sz_force_unlock(malloc_zone_t *zone) { munlock(&((szone_t *)zone)->lock); }
static void sz_reinit_lock(malloc_zone_t *zone) { ((szone_t *)zone)->lock.v = 0; }
static boolean_t sz_zone_locked(malloc_zone_t *zone) {
    return __atomic_load_n(&((szone_t *)zone)->lock.v, __ATOMIC_RELAXED);
}

static malloc_introspection_t sz_introspect = {
    .enumerator = sz_enumerator,
    .good_size = sz_good_size,
    .check = sz_check,
    .force_lock = sz_force_lock,
    .force_unlock = sz_force_unlock,
    .statistics = sz_statistics,
    .zone_locked = sz_zone_locked,
    .reinit_lock = sz_reinit_lock,
    .task_statistics = sz_task_statistics,
};

const char *szone_set_name(malloc_zone_t *zone, const char *name) {
    szone_t *z = (szone_t *)zone;
    if (!name)
        return zone->zone_name = NULL;
    size_t n = 0;
    while (name[n] && n + 1 < sizeof z->name)
        n++;
    mcopy(z->name, name, n);
    z->name[n] = 0;
    return zone->zone_name = z->name;
}

int szone_owns_struct(malloc_zone_t *zone) { return zone->introspect == &sz_introspect; }

malloc_zone_t *szone_create(const char *name) {
    szone_t *z = mvm_alloc(round_up(sizeof(szone_t), PAGE), VM_MEMORY_MALLOC);
    if (!z)
        return NULL;
    rack_init(&z->tiny, TINY_SHIFT, TINY_MAX, 1UL << 20, VM_MEMORY_MALLOC_TINY);
    rack_init(&z->small, SMALL_SHIFT, SMALL_MAX, 8UL << 20, VM_MEMORY_MALLOC_SMALL);
    malloc_zone_t *b = &z->basic;
    b->size = sz_size;
    b->malloc = sz_malloc;
    b->calloc = sz_calloc;
    b->valloc = sz_valloc;
    b->free = sz_free;
    b->realloc = zone_generic_realloc;
    b->destroy = sz_destroy;
    b->batch_malloc = zone_generic_batch_malloc;
    b->batch_free = zone_generic_batch_free;
    b->introspect = &sz_introspect;
    b->version = 13;
    b->memalign = sz_memalign;
    b->free_definite_size = sz_free_definite_size;
    b->pressure_relief = sz_pressure_relief;
    b->claimed_address = sz_claimed_address;
    b->try_free_default = sz_try_free_default;
    szone_set_name(b, name);
    return b;
}
