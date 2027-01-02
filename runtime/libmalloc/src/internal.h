/* Tirol libmalloc internals (L07). Original, Apache-2.0. */
#ifndef TIROL_MALLOC_INTERNAL_H
#define TIROL_MALLOC_INTERNAL_H
#include "malloc.h"

typedef unsigned long uintptr_t;
typedef unsigned char uint8_t;
#define NULL ((void *)0)

/* Imports. Mach-O: libsystem_kernel (L04) and libsystem_c. Guest harness: harness/crt.c. */
extern unsigned mach_task_self_;
kern_return_t mach_vm_allocate(unsigned task, uint64_t *addr, uint64_t size, int flags);
kern_return_t mach_vm_deallocate(unsigned task, uint64_t addr, uint64_t size);
long write(int fd, const void *buf, size_t n);
int getpid(void);
const char *getprogname(void);
int *__error(void);
void abort(void) __attribute__((noreturn));

/* Interface facts (xnu osfmk/mach/vm_statistics.h, vm_param.h; recorded in PROVENANCE.json). */
#define PAGE 16384UL
#define VM_FLAGS_ANYWHERE 1
#define VM_MAKE_TAG(t) ((int)((unsigned)(t) << 24))
#define VM_MEMORY_MALLOC 1
#define VM_MEMORY_MALLOC_SMALL 2
#define VM_MEMORY_MALLOC_LARGE 3
#define VM_MEMORY_MALLOC_TINY 7
#define VM_MEMORY_MALLOC_NANO 11
#define ENOMEM 12
#define EINVAL 22

/* Size classes (Tirol choices; see README "Size classes"). */
#define TINY_SHIFT 4
#define TINY_MAX 1008UL
#define SMALL_SHIFT 9
#define SMALL_MAX 15360UL
#define NANO_MAX 256UL

typedef struct { volatile int v; } mlock_t;
static inline void mlock(mlock_t *l) {
    while (__atomic_exchange_n(&l->v, 1, __ATOMIC_ACQUIRE))
        while (__atomic_load_n(&l->v, __ATOMIC_RELAXED)) {}
}
static inline void munlock(mlock_t *l) { __atomic_store_n(&l->v, 0, __ATOMIC_RELEASE); }

static inline size_t round_up(size_t v, size_t a) { return (v + a - 1) & ~(a - 1); }

void *mvm_alloc(size_t size, unsigned tag);
void mvm_free(void *p, size_t size);
void mzero(void *p, size_t n);
void mcopy(void *d, const void *s, size_t n);
void malloc_report_free_error(malloc_zone_t *zone, const void *ptr) __attribute__((noreturn));
void malloc_set_enomem(void);
kern_return_t malloc_local_reader(task_t task, vm_address_t addr, vm_size_t size, void **out);

/* Range batching for enumerators. */
typedef struct {
    task_t task;
    void *ctx;
    vm_range_recorder_t *rec;
    unsigned type, n;
    vm_range_t buf[32];
} rbatch_t;
void rb_init(rbatch_t *b, task_t task, void *ctx, vm_range_recorder_t *rec);
void rb_add(rbatch_t *b, unsigned type, vm_address_t a, vm_size_t s);
void rb_flush(rbatch_t *b);

/* Generic zone helpers built on a zone's own malloc/size/free. */
void *zone_generic_realloc(malloc_zone_t *z, void *p, size_t size);
unsigned zone_generic_batch_malloc(malloc_zone_t *z, size_t size, void **r, unsigned n);
void zone_generic_batch_free(malloc_zone_t *z, void **p, unsigned n);

malloc_zone_t *szone_create(const char *name);
malloc_zone_t *nano_create(malloc_zone_t *helper);

/* Negative-control builds (tools/mutants.py) define exactly one of these. */
#if defined(L07_MUTANT_NO_OWNER_CHECK) || defined(L07_MUTANT_ENUM_SKIP_LAST) || \
    defined(L07_MUTANT_GOOD_SIZE) || defined(L07_MUTANT_SIZE_REQUEST) || \
    defined(L07_MUTANT_NO_COALESCE) || defined(L07_MUTANT_STATS)
#define L07_MUTANT 1
#endif
#endif
