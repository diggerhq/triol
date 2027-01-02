/* Tirol libmalloc (L07): zone registry, the public malloc API, error reporting and
 * helpers shared by the zones. Original, Apache-2.0.
 *
 * malloc_zones[0] is the default zone (nano, "DefaultMallocZone") and malloc_zones[1]
 * its helper scalable zone ("MallocHelperZone"), as Darwin reports them. The registry is
 * set up on first use. One spin lock guards registration. */
#include "internal.h"

#define MAX_ZONES 64

static malloc_zone_t *zone_array[MAX_ZONES];
malloc_zone_t **malloc_zones = zone_array;
unsigned malloc_num_zones;
static mlock_t registry_lock;
static volatile int initialised;

const char *szone_set_name(malloc_zone_t *zone, const char *name);
int szone_owns_struct(malloc_zone_t *zone);

/* ---------------------------------------------------------------- helpers */

void mzero(void *p, size_t n) {
    volatile uint8_t *d = p;
    while (n--)
        *d++ = 0;
}

void mcopy(void *dst, const void *src, size_t n) {
    volatile uint8_t *d = dst;
    const uint8_t *s = src;
    while (n--)
        *d++ = *s++;
}

void *mvm_alloc(size_t size, unsigned tag) {
    uint64_t a = 0;
    if (mach_vm_allocate(mach_task_self_, &a, round_up(size, PAGE),
                         VM_FLAGS_ANYWHERE | VM_MAKE_TAG(tag)) != KERN_SUCCESS)
        return NULL;
    return (void *)a;
}

void mvm_free(void *p, size_t size) {
    mach_vm_deallocate(mach_task_self_, (uint64_t)p, round_up(size, PAGE));
}

void malloc_set_enomem(void) { *__error() = ENOMEM; }

kern_return_t malloc_local_reader(task_t task, vm_address_t addr, vm_size_t size, void **out) {
    (void)task;
    (void)size;
    *out = (void *)addr;
    return KERN_SUCCESS;
}

/* Field by field: an aggregate initializer would become a bzero call on Darwin. */
void rb_init(rbatch_t *b, task_t task, void *ctx, vm_range_recorder_t *rec) {
    b->task = task;
    b->ctx = ctx;
    b->rec = rec;
    b->n = 0;
    b->type = 0;
}

void rb_flush(rbatch_t *b) {
    if (b->n)
        b->rec(b->task, b->ctx, b->type, b->buf, b->n);
    b->n = 0;
}

void rb_add(rbatch_t *b, unsigned type, vm_address_t a, vm_size_t s) {
    if (b->n && (b->type != type || b->n == sizeof b->buf / sizeof b->buf[0]))
        rb_flush(b);
    b->type = type;
    b->buf[b->n].address = a;
    b->buf[b->n].size = s;
    b->n++;
}

void *zone_generic_realloc(malloc_zone_t *z, void *p, size_t size) {
    if (!p)
        return z->malloc(z, size);
    size_t old = z->size(z, p);
    if (!old)
        malloc_report_free_error(z, p);
    if (size <= old && z->introspect->good_size(z, size) == old)
        return p;
    void *n = z->malloc(z, size);
    if (!n)
        return NULL;
    mcopy(n, p, old < size ? old : size);
    z->free(z, p);
    return n;
}

unsigned zone_generic_batch_malloc(malloc_zone_t *z, size_t size, void **r, unsigned n) {
    unsigned k = 0;
    while (k < n && (r[k] = z->malloc(z, size)))
        k++;
    return k;
}

void zone_generic_batch_free(malloc_zone_t *z, void **p, unsigned n) {
    for (unsigned k = 0; k < n; k++)
        if (p[k])
            z->free(z, p[k]);
}

/* ---------------------------------------------------------------- diagnostics */

typedef struct {
    char b[256];
    unsigned n;
} sbuf_t;

static void sb_str(sbuf_t *s, const char *t) {
    while (t && *t && s->n < sizeof s->b)
        s->b[s->n++] = *t++;
}

static void sb_num(sbuf_t *s, uint64_t v, unsigned base) {
    char t[24];
    int i = 0;
    do {
        t[i++] = "0123456789abcdef"[v % base];
        v /= base;
    } while (v);
    while (i && s->n < sizeof s->b)
        s->b[s->n++] = t[--i];
}

static void prefix(sbuf_t *s) {
    uint64_t self = 0, tsd;
    __asm__ volatile("mrs %0, tpidrro_el0" : "=r"(tsd));
    if (tsd)
        self = *(uint64_t *)tsd; /* TSD slot 0 holds pthread_self */
    sb_str(s, getprogname());
    sb_str(s, "(");
    sb_num(s, (uint64_t)getpid(), 10);
    sb_str(s, ",0x");
    sb_num(s, self, 16);
    sb_str(s, ") malloc: ");
}

__attribute__((noinline)) void malloc_error_break(void) { __asm__ volatile(""); }

void malloc_report_free_error(malloc_zone_t *zone, const void *ptr) {
    (void)zone;
    sbuf_t s;
    s.n = 0;
    prefix(&s);
    sb_str(&s, "*** error for object 0x");
    sb_num(&s, (uint64_t)ptr, 16);
    sb_str(&s, ": pointer being freed was not allocated\n");
    write(2, s.b, s.n);
    s.n = 0;
    prefix(&s);
    sb_str(&s, "*** set a breakpoint in malloc_error_break to debug\n");
    write(2, s.b, s.n);
    malloc_error_break();
    abort();
}

/* ---------------------------------------------------------------- registry */

static void init(void) {
    if (__atomic_load_n(&initialised, __ATOMIC_ACQUIRE))
        return;
    mlock(&registry_lock);
    if (!initialised) {
        malloc_zone_t *helper = szone_create("MallocHelperZone");
        malloc_zone_t *nano = helper ? nano_create(helper) : NULL;
        if (!nano) {
            munlock(&registry_lock);
            abort();
        }
        zone_array[0] = nano;
        zone_array[1] = helper;
        malloc_num_zones = 2;
        __atomic_store_n(&initialised, 1, __ATOMIC_RELEASE);
    }
    munlock(&registry_lock);
}

static malloc_zone_t *find_zone(const void *ptr, size_t *size) {
    init();
    for (unsigned k = 0; k < malloc_num_zones; k++) {
        malloc_zone_t *z = malloc_zones[k];
        size_t s = z->size(z, ptr);
        if (s) {
            if (size)
                *size = s;
            return z;
        }
    }
    return NULL;
}

void malloc_zone_register(malloc_zone_t *zone) {
    init();
    mlock(&registry_lock);
    if (malloc_num_zones < MAX_ZONES)
        zone_array[malloc_num_zones++] = zone;
    munlock(&registry_lock);
}

void malloc_zone_unregister(malloc_zone_t *zone) {
    mlock(&registry_lock);
    for (unsigned k = 0; k < malloc_num_zones; k++)
        if (zone_array[k] == zone) {
            for (; k + 1 < malloc_num_zones; k++)
                zone_array[k] = zone_array[k + 1];
            zone_array[--malloc_num_zones] = NULL;
            break;
        }
    munlock(&registry_lock);
}

malloc_zone_t *malloc_default_zone(void) {
    init();
    return malloc_zones[0];
}

malloc_zone_t *malloc_create_zone(vm_size_t start_size, unsigned flags) {
    (void)start_size;
    (void)flags;
    init();
    malloc_zone_t *z = szone_create(NULL);
    if (z)
        malloc_zone_register(z);
    return z;
}

void malloc_destroy_zone(malloc_zone_t *zone) {
    malloc_zone_unregister(zone);
    zone->destroy(zone);
}

malloc_zone_t *malloc_zone_from_ptr(const void *ptr) { return ptr ? find_zone(ptr, NULL) : NULL; }

void malloc_set_zone_name(malloc_zone_t *zone, const char *name) {
    if (szone_owns_struct(zone))
        szone_set_name(zone, name);
    else
        zone->zone_name = name;
}

const char *malloc_get_zone_name(malloc_zone_t *zone) { return zone->zone_name; }

kern_return_t malloc_get_all_zones(task_t task, memory_reader_t reader,
                                   vm_address_t **addresses, unsigned *count) {
    init();
    if (!reader) {
        *addresses = (vm_address_t *)malloc_zones;
        *count = malloc_num_zones;
        return KERN_SUCCESS;
    }
    void *n, *arr, *zones;
    kern_return_t err = reader(task, (vm_address_t)&malloc_num_zones, sizeof(unsigned), &n);
    if (!err)
        err = reader(task, (vm_address_t)&malloc_zones, sizeof(void *), &arr);
    if (err)
        return err;
    unsigned c = *(unsigned *)n;
    err = reader(task, *(vm_address_t *)arr, c * sizeof(vm_address_t), &zones);
    if (err)
        return err;
    *addresses = zones;
    *count = c;
    return KERN_SUCCESS;
}

/* ---------------------------------------------------------------- zone calls */

void *malloc_zone_malloc(malloc_zone_t *z, size_t size) { return z->malloc(z, size); }
void *malloc_zone_calloc(malloc_zone_t *z, size_t n, size_t size) { return z->calloc(z, n, size); }
void *malloc_zone_valloc(malloc_zone_t *z, size_t size) { return z->valloc(z, size); }
void *malloc_zone_realloc(malloc_zone_t *z, void *p, size_t size) { return z->realloc(z, p, size); }
void malloc_zone_free(malloc_zone_t *z, void *p) { z->free(z, p); }

void *malloc_zone_memalign(malloc_zone_t *z, size_t align, size_t size) {
    if (z->version < 5 || !z->memalign)
        return NULL;
    if (align & (align - 1))
        return NULL;
    return z->memalign(z, align, size);
}

unsigned malloc_zone_batch_malloc(malloc_zone_t *z, size_t size, void **r, unsigned n) {
    return z->batch_malloc ? z->batch_malloc(z, size, r, n) : 0;
}

void malloc_zone_batch_free(malloc_zone_t *z, void **p, unsigned n) {
    if (z->batch_free)
        z->batch_free(z, p, n);
    else
        zone_generic_batch_free(z, p, n);
}

size_t malloc_zone_pressure_relief(malloc_zone_t *z, size_t goal) {
    if (!z) {
        size_t t = 0;
        init();
        for (unsigned k = 0; k < malloc_num_zones; k++)
            t += malloc_zone_pressure_relief(malloc_zones[k], goal);
        return t;
    }
    return z->version >= 8 && z->pressure_relief ? z->pressure_relief(z, goal) : 0;
}

boolean_t malloc_zone_claimed_address(malloc_zone_t *z, void *p) {
    if (z->version >= 10 && z->claimed_address)
        return z->claimed_address(z, p);
    return 1; /* unknown: Darwin's documented conservative answer */
}

boolean_t malloc_zone_check(malloc_zone_t *z) {
    if (!z) {
        init();
        for (unsigned k = 0; k < malloc_num_zones; k++)
            if (!malloc_zone_check(malloc_zones[k]))
                return 0;
        return 1;
    }
    return z->introspect->check ? z->introspect->check(z) : 1;
}

void malloc_zone_statistics(malloc_zone_t *z, malloc_statistics_t *s) {
    if (z) {
        z->introspect->statistics(z, s);
        return;
    }
    init();
    mzero(s, sizeof *s);
    for (unsigned k = 0; k < malloc_num_zones; k++) {
        malloc_statistics_t t;
        malloc_zones[k]->introspect->statistics(malloc_zones[k], &t);
        s->blocks_in_use += t.blocks_in_use;
        s->size_in_use += t.size_in_use;
        s->max_size_in_use += t.max_size_in_use;
        s->size_allocated += t.size_allocated;
    }
}

/* ---------------------------------------------------------------- the C API */

void *malloc(size_t size) { return malloc_zone_malloc(malloc_default_zone(), size); }
void *calloc(size_t n, size_t size) { return malloc_zone_calloc(malloc_default_zone(), n, size); }
void *valloc(size_t size) { return malloc_zone_valloc(malloc_default_zone(), size); }

void free(void *p) {
    if (!p)
        return;
    malloc_zone_t *z = find_zone(p, NULL);
    if (!z)
        malloc_report_free_error(NULL, p);
    z->free(z, p);
}

void *realloc(void *p, size_t size) {
    if (!p)
        return malloc(size);
    malloc_zone_t *z = find_zone(p, NULL);
    if (!z)
        malloc_report_free_error(NULL, p);
    return z->realloc(z, p, size);
}

void *reallocf(void *p, size_t size) {
    void *n = realloc(p, size);
    if (!n && p)
        free(p);
    return n;
}

int posix_memalign(void **out, size_t align, size_t size) {
    if (!align || (align & (align - 1)) || align % sizeof(void *))
        return EINVAL;
    void *p = malloc_zone_memalign(malloc_default_zone(), align, size);
    if (!p)
        return ENOMEM;
    *out = p;
    return 0;
}

void *aligned_alloc(size_t align, size_t size) {
    if (!align || (align & (align - 1))) {
        *__error() = EINVAL;
        return NULL;
    }
    return malloc_zone_memalign(malloc_default_zone(), align < sizeof(void *) ? sizeof(void *) : align, size);
}

size_t malloc_size(const void *p) {
    size_t s = 0;
    if (p)
        find_zone(p, &s);
    return s;
}

size_t malloc_good_size(size_t size) {
    malloc_zone_t *z = malloc_default_zone();
    return z->introspect->good_size(z, size);
}

