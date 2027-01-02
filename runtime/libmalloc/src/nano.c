/* Tirol nano zone (L07). Original design, Apache-2.0.
 *
 * Blocks of at most NANO_MAX bytes in 16-byte size classes. Arenas of 1 MiB come from
 * mach_vm_allocate (tag VM_MEMORY_MALLOC_NANO) and are cut into 16 KiB slabs; a slab
 * serves one class. Each slab keeps an in-use bitmap (validation and enumeration), a
 * free list threaded through freed slots and a bump index for never-used slots.
 * Anything larger, or anything once the arenas are full, goes to the helper scalable
 * zone, and a free() of a pointer outside the arenas is handed to the helper, which
 * reports it if it does not own it either. One spin lock guards the zone. */
#include "internal.h"

#define NCLASSES (NANO_MAX / 16)
#define SLAB 16384UL
#define ARENA (1UL << 20)
#define SLABS_PER_ARENA (ARENA / SLAB)
#define MAX_ARENAS 4
#define MAX_SLABS (MAX_ARENAS * SLABS_PER_ARENA)

typedef struct slab {
    unsigned short cls; /* 0: unassigned, else block size / 16 */
    unsigned short nslots, fresh, nfree;
    void *freelist;
    uint64_t used[SLAB / 16 / 64];
} slab_t;

typedef struct nzone {
    malloc_zone_t basic; /* must stay first */
    mlock_t lock;
    malloc_zone_t *helper;
    unsigned narenas;
    vm_address_t arenas[MAX_ARENAS];
    unsigned cur[NCLASSES + 1]; /* slab index + 1 of the class's current slab */
    malloc_statistics_t stats;
    slab_t slabs[MAX_SLABS];
} nzone_t;

static malloc_introspection_t nano_introspect;

static inline int ubit(const slab_t *s, unsigned i) { return (s->used[i >> 6] >> (i & 63)) & 1; }

/* Slab index of p, or -1 if p is outside every arena. */
static int slab_of(const nzone_t *z, vm_address_t p) {
    for (unsigned a = 0; a < z->narenas; a++)
        if (p >= z->arenas[a] && p - z->arenas[a] < ARENA)
            return (int)(a * SLABS_PER_ARENA + (p - z->arenas[a]) / SLAB);
    return -1;
}

static inline vm_address_t slab_base(const nzone_t *z, unsigned k) {
    return z->arenas[k / SLABS_PER_ARENA] + (k % SLABS_PER_ARENA) * SLAB;
}

static int slab_has_room(const slab_t *s) { return s->freelist || s->fresh < s->nslots; }

static int find_slab(nzone_t *z, unsigned cls) {
    unsigned c = z->cur[cls];
    if (c && slab_has_room(&z->slabs[c - 1]))
        return (int)c - 1;
    unsigned total = z->narenas * SLABS_PER_ARENA;
    for (unsigned k = 0; k < total; k++)
        if (z->slabs[k].cls == cls && slab_has_room(&z->slabs[k]))
            return (int)k;
    unsigned k = 0;
    while (k < total && z->slabs[k].cls)
        k++;
    if (k == total) {
        if (z->narenas == MAX_ARENAS)
            return -1;
        void *a = mvm_alloc(ARENA, VM_MEMORY_MALLOC_NANO);
        if (!a)
            return -1;
        z->arenas[z->narenas++] = (vm_address_t)a;
        z->stats.size_allocated += ARENA;
    }
    slab_t *s = &z->slabs[k];
    s->cls = (unsigned short)cls;
    s->nslots = (unsigned short)(SLAB / (cls * 16));
    s->fresh = 0;
    s->nfree = s->nslots;
    s->freelist = NULL;
    return (int)k;
}

static void *nano_malloc_locked(nzone_t *z, size_t size) {
    unsigned cls = (unsigned)((size ? size : 1) + 15) >> 4;
    int k = find_slab(z, cls);
    if (k < 0)
        return NULL;
    slab_t *s = &z->slabs[k];
    z->cur[cls] = (unsigned)k + 1;
    vm_address_t p;
    if (s->freelist) {
        p = (vm_address_t)s->freelist;
        s->freelist = *(void **)p;
        *(void **)p = NULL;
    } else {
        p = slab_base(z, (unsigned)k) + (vm_address_t)s->fresh++ * cls * 16;
    }
    unsigned i = (unsigned)((p - slab_base(z, (unsigned)k)) / (cls * 16));
    s->used[i >> 6] |= 1ULL << (i & 63);
    s->nfree--;
    z->stats.blocks_in_use++;
    z->stats.size_in_use += cls * 16;
    if (z->stats.size_in_use > z->stats.max_size_in_use)
        z->stats.max_size_in_use = z->stats.size_in_use;
    return (void *)p;
}

static void *nano_malloc(malloc_zone_t *zone, size_t size) {
    nzone_t *z = (nzone_t *)zone;
    if (size > NANO_MAX)
        return z->helper->malloc(z->helper, size);
    mlock(&z->lock);
    void *p = nano_malloc_locked(z, size);
    munlock(&z->lock);
    return p ? p : z->helper->malloc(z->helper, size);
}

static void *nano_calloc(malloc_zone_t *zone, size_t n, size_t size) {
    nzone_t *z = (nzone_t *)zone;
    size_t total;
    if (__builtin_mul_overflow(n, size, &total)) {
        malloc_set_enomem();
        return NULL;
    }
    if (total > NANO_MAX)
        return z->helper->calloc(z->helper, 1, total);
    void *p = nano_malloc(zone, total);
    if (p)
        mzero(p, zone->size(zone, p));
    return p;
}

static void *nano_valloc(malloc_zone_t *zone, size_t size) {
    nzone_t *z = (nzone_t *)zone;
    return z->helper->valloc(z->helper, size);
}

static void *nano_memalign(malloc_zone_t *zone, size_t align, size_t size) {
    nzone_t *z = (nzone_t *)zone;
    if (align <= 16)
        return nano_malloc(zone, size);
    return z->helper->memalign(z->helper, align, size);
}

/* Slot size if p is the start of an in-use nano block, else 0. k is p's slab. */
static size_t slot_size(const nzone_t *z, int k, vm_address_t p) {
    if (k < 0)
        return 0;
    const slab_t *s = &z->slabs[k];
    if (!s->cls)
        return 0;
    size_t bs = (size_t)s->cls * 16, off = p - slab_base(z, (unsigned)k);
    if (off % bs || off / bs >= s->fresh || !ubit(s, (unsigned)(off / bs)))
        return 0;
    return bs;
}

static size_t nano_size(malloc_zone_t *zone, const void *ptr) {
    nzone_t *z = (nzone_t *)zone;
    vm_address_t p = (vm_address_t)ptr;
    mlock(&z->lock);
    int k = slab_of(z, p);
    size_t s = slot_size(z, k, p);
    munlock(&z->lock);
    if (k < 0)
        return z->helper->size(z->helper, ptr);
    return s;
}

static void nano_free(malloc_zone_t *zone, void *ptr) {
    nzone_t *z = (nzone_t *)zone;
    vm_address_t p = (vm_address_t)ptr;
    if (!ptr)
        return;
    mlock(&z->lock);
    int k = slab_of(z, p);
    if (k < 0) {
        munlock(&z->lock);
        z->helper->free(z->helper, ptr);
        return;
    }
    size_t bs = slot_size(z, k, p);
    if (bs) {
        slab_t *s = &z->slabs[k];
        unsigned i = (unsigned)((p - slab_base(z, (unsigned)k)) / bs);
        s->used[i >> 6] &= ~(1ULL << (i & 63));
        *(void **)p = s->freelist;
        s->freelist = ptr;
        s->nfree++;
        z->stats.blocks_in_use--;
        z->stats.size_in_use -= bs;
    }
    munlock(&z->lock);
    if (!bs)
        malloc_report_free_error(zone, ptr);
}

static void nano_free_definite_size(malloc_zone_t *zone, void *ptr, size_t size) {
    (void)size;
    nano_free(zone, ptr);
}

static void nano_destroy(malloc_zone_t *zone) {
    (void)zone; /* the default zone is never destroyed */
}

static size_t nano_good_size(malloc_zone_t *zone, size_t size) {
    nzone_t *z = (nzone_t *)zone;
    if (size <= NANO_MAX)
        return size ? round_up(size, 16) : 16;
    return z->helper->introspect->good_size(z->helper, size);
}

static size_t nano_pressure_relief(malloc_zone_t *zone, size_t goal) {
    (void)zone;
    (void)goal;
    return 0;
}

static boolean_t nano_claimed_address(malloc_zone_t *zone, void *ptr) {
    nzone_t *z = (nzone_t *)zone;
    mlock(&z->lock);
    int r = slab_of(z, (vm_address_t)ptr) >= 0;
    munlock(&z->lock);
    return r;
}

static kern_return_t nano_enumerator(task_t task, void *ctx, unsigned mask, vm_address_t zaddr,
                                     memory_reader_t reader, vm_range_recorder_t recorder) {
    if (!reader)
        reader = malloc_local_reader;
    void *local;
    kern_return_t err = reader(task, zaddr, sizeof(nzone_t), &local);
    if (err)
        return err;
    const nzone_t *z = local; /* read-only walk; no second reader call while in use */
    rbatch_t b;
    rb_init(&b, task, ctx, recorder);
    if (mask & MALLOC_ADMIN_REGION_RANGE_TYPE)
        rb_add(&b, MALLOC_ADMIN_REGION_RANGE_TYPE, zaddr, round_up(sizeof(nzone_t), PAGE));
    for (unsigned a = 0; a < z->narenas; a++)
        if (mask & MALLOC_PTR_REGION_RANGE_TYPE)
            rb_add(&b, MALLOC_PTR_REGION_RANGE_TYPE, z->arenas[a], ARENA);
    if (mask & MALLOC_PTR_IN_USE_RANGE_TYPE)
        for (unsigned k = 0; k < z->narenas * SLABS_PER_ARENA; k++) {
            const slab_t *s = &z->slabs[k];
            for (unsigned i = 0; s->cls && i < s->fresh; i++)
                if (ubit(s, i))
                    rb_add(&b, MALLOC_PTR_IN_USE_RANGE_TYPE,
                           slab_base(z, k) + (vm_address_t)i * s->cls * 16, s->cls * 16UL);
        }
    rb_flush(&b);
    return KERN_SUCCESS;
}

static boolean_t nano_check(malloc_zone_t *zone) {
    nzone_t *z = (nzone_t *)zone;
    unsigned blocks = 0;
    size_t bytes = 0;
    int ok = 1;
    mlock(&z->lock);
    for (unsigned k = 0; k < z->narenas * SLABS_PER_ARENA; k++) {
        const slab_t *s = &z->slabs[k];
        unsigned used = 0, listed = 0;
        for (unsigned i = 0; s->cls && i < s->fresh; i++)
            used += ubit(s, i);
        for (void **f = s->freelist; f && ok; f = *f) {
            int kk = slab_of(z, (vm_address_t)f);
            ok = kk == (int)k && !slot_size(z, kk, (vm_address_t)f) && ++listed <= s->fresh;
        }
        ok = ok && s->nfree == s->nslots - used && listed == s->fresh - used;
        blocks += used;
        bytes += (size_t)used * s->cls * 16;
    }
    ok = ok && blocks == z->stats.blocks_in_use && bytes == z->stats.size_in_use;
    munlock(&z->lock);
    return ok && z->helper->introspect->check(z->helper);
}

static void nano_statistics(malloc_zone_t *zone, malloc_statistics_t *s) {
    nzone_t *z = (nzone_t *)zone;
    mlock(&z->lock);
    *s = z->stats;
    munlock(&z->lock);
}

static void nano_force_lock(malloc_zone_t *zone) { mlock(&((nzone_t *)zone)->lock); }
static void nano_force_unlock(malloc_zone_t *zone) { munlock(&((nzone_t *)zone)->lock); }
static void nano_reinit_lock(malloc_zone_t *zone) { ((nzone_t *)zone)->lock.v = 0; }
static boolean_t nano_zone_locked(malloc_zone_t *zone) {
    return __atomic_load_n(&((nzone_t *)zone)->lock.v, __ATOMIC_RELAXED);
}

static malloc_introspection_t nano_introspect = {
    .enumerator = nano_enumerator,
    .good_size = nano_good_size,
    .check = nano_check,
    .force_lock = nano_force_lock,
    .force_unlock = nano_force_unlock,
    .statistics = nano_statistics,
    .zone_locked = nano_zone_locked,
    .reinit_lock = nano_reinit_lock,
};

malloc_zone_t *nano_create(malloc_zone_t *helper) {
    nzone_t *z = mvm_alloc(round_up(sizeof(nzone_t), PAGE), VM_MEMORY_MALLOC);
    if (!z)
        return NULL;
    z->helper = helper;
    malloc_zone_t *b = &z->basic;
    b->size = nano_size;
    b->malloc = nano_malloc;
    b->calloc = nano_calloc;
    b->valloc = nano_valloc;
    b->free = nano_free;
    b->realloc = zone_generic_realloc;
    b->destroy = nano_destroy;
    b->zone_name = "DefaultMallocZone";
    b->batch_malloc = zone_generic_batch_malloc;
    b->batch_free = zone_generic_batch_free;
    b->introspect = &nano_introspect;
    b->version = 13;
    b->memalign = nano_memalign;
    b->free_definite_size = nano_free_definite_size;
    b->pressure_relief = nano_pressure_relief;
    b->claimed_address = nano_claimed_address;
    b->try_free_default = nano_free;
    return b;
}
