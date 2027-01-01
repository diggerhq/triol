/* Tirol libmalloc public interface (L07). Original, Apache-2.0.
 *
 * Layouts and prototypes are interface facts of Darwin's <malloc/malloc.h>
 * (public documentation and the public header's field order); no header text is
 * copied. Only the subset Tirol implements is declared. */
#ifndef TIROL_MALLOC_H
#define TIROL_MALLOC_H

typedef unsigned long size_t;
typedef unsigned long long uint64_t;
typedef unsigned int uint32_t;
typedef unsigned long vm_address_t;
typedef unsigned long vm_size_t;
typedef unsigned int task_t;
typedef int kern_return_t;
typedef int boolean_t;

#define KERN_SUCCESS 0

typedef struct vm_range {
    vm_address_t address;
    vm_size_t size;
} vm_range_t;

typedef struct malloc_statistics_t {
    unsigned blocks_in_use;
    size_t size_in_use;
    size_t max_size_in_use;
    size_t size_allocated;
} malloc_statistics_t;

typedef kern_return_t memory_reader_t(task_t remote_task, vm_address_t remote_address,
                                      vm_size_t size, void **local_memory);
typedef void vm_range_recorder_t(task_t task, void *context, unsigned type,
                                 vm_range_t *ranges, unsigned count);
typedef void print_task_printer_t(const char *fmt, ...);

#define MALLOC_PTR_IN_USE_RANGE_TYPE 1
#define MALLOC_PTR_REGION_RANGE_TYPE 2
#define MALLOC_ADMIN_REGION_RANGE_TYPE 4
#define MALLOC_ZONE_SPECIFIC_FLAGS 0xff00

struct malloc_introspection_t;

typedef struct _malloc_zone_t {
    void *reserved1;
    void *reserved2;
    size_t (*size)(struct _malloc_zone_t *zone, const void *ptr);
    void *(*malloc)(struct _malloc_zone_t *zone, size_t size);
    void *(*calloc)(struct _malloc_zone_t *zone, size_t num_items, size_t size);
    void *(*valloc)(struct _malloc_zone_t *zone, size_t size);
    void (*free)(struct _malloc_zone_t *zone, void *ptr);
    void *(*realloc)(struct _malloc_zone_t *zone, void *ptr, size_t size);
    void (*destroy)(struct _malloc_zone_t *zone);
    const char *zone_name;
    unsigned (*batch_malloc)(struct _malloc_zone_t *zone, size_t size, void **results,
                             unsigned num_requested);
    void (*batch_free)(struct _malloc_zone_t *zone, void **to_be_freed, unsigned num);
    struct malloc_introspection_t *introspect;
    unsigned version;
    void *(*memalign)(struct _malloc_zone_t *zone, size_t alignment, size_t size);
    void (*free_definite_size)(struct _malloc_zone_t *zone, void *ptr, size_t size);
    size_t (*pressure_relief)(struct _malloc_zone_t *zone, size_t goal);
    boolean_t (*claimed_address)(struct _malloc_zone_t *zone, void *ptr);
    void (*try_free_default)(struct _malloc_zone_t *zone, void *ptr);
} malloc_zone_t;

typedef struct malloc_introspection_t {
    kern_return_t (*enumerator)(task_t task, void *context, unsigned type_mask,
                                vm_address_t zone_address, memory_reader_t reader,
                                vm_range_recorder_t recorder);
    size_t (*good_size)(malloc_zone_t *zone, size_t size);
    boolean_t (*check)(malloc_zone_t *zone);
    void (*print)(malloc_zone_t *zone, boolean_t verbose);
    void (*log)(malloc_zone_t *zone, void *address);
    void (*force_lock)(malloc_zone_t *zone);
    void (*force_unlock)(malloc_zone_t *zone);
    void (*statistics)(malloc_zone_t *zone, malloc_statistics_t *stats);
    boolean_t (*zone_locked)(malloc_zone_t *zone);
    boolean_t (*enable_discharge_checking)(malloc_zone_t *zone);
    void (*disable_discharge_checking)(malloc_zone_t *zone);
    void (*discharge)(malloc_zone_t *zone, void *memory);
    void *enumerate_discharged_pointers;
    void (*reinit_lock)(malloc_zone_t *zone);
    void (*print_task)(task_t task, unsigned level, vm_address_t zone_address,
                       memory_reader_t reader, print_task_printer_t printer);
    void (*task_statistics)(task_t task, vm_address_t zone_address, memory_reader_t reader,
                            malloc_statistics_t *stats);
} malloc_introspection_t;

extern malloc_zone_t **malloc_zones;
extern unsigned malloc_num_zones;

void *malloc(size_t size);
void *calloc(size_t n, size_t size);
void *realloc(void *ptr, size_t size);
void *reallocf(void *ptr, size_t size);
void *valloc(size_t size);
void *aligned_alloc(size_t alignment, size_t size);
int posix_memalign(void **out, size_t alignment, size_t size);
void free(void *ptr);

size_t malloc_size(const void *ptr);
size_t malloc_good_size(size_t size);

malloc_zone_t *malloc_default_zone(void);
malloc_zone_t *malloc_create_zone(vm_size_t start_size, unsigned flags);
void malloc_destroy_zone(malloc_zone_t *zone);
malloc_zone_t *malloc_zone_from_ptr(const void *ptr);
void *malloc_zone_malloc(malloc_zone_t *zone, size_t size);
void *malloc_zone_calloc(malloc_zone_t *zone, size_t n, size_t size);
void *malloc_zone_valloc(malloc_zone_t *zone, size_t size);
void *malloc_zone_realloc(malloc_zone_t *zone, void *ptr, size_t size);
void *malloc_zone_memalign(malloc_zone_t *zone, size_t alignment, size_t size);
void malloc_zone_free(malloc_zone_t *zone, void *ptr);
unsigned malloc_zone_batch_malloc(malloc_zone_t *zone, size_t size, void **results,
                                  unsigned num_requested);
void malloc_zone_batch_free(malloc_zone_t *zone, void **to_be_freed, unsigned num);
void malloc_zone_register(malloc_zone_t *zone);
void malloc_zone_unregister(malloc_zone_t *zone);
void malloc_set_zone_name(malloc_zone_t *zone, const char *name);
const char *malloc_get_zone_name(malloc_zone_t *zone);
size_t malloc_zone_pressure_relief(malloc_zone_t *zone, size_t goal);
boolean_t malloc_zone_claimed_address(malloc_zone_t *zone, void *ptr);
boolean_t malloc_zone_check(malloc_zone_t *zone);
void malloc_zone_statistics(malloc_zone_t *zone, malloc_statistics_t *stats);
kern_return_t malloc_get_all_zones(task_t task, memory_reader_t reader,
                                   vm_address_t **addresses, unsigned *count);
void malloc_error_break(void);

/* Declared so callers link; Tirol traps with T0 UNSUPPORTED (see unsupported.list). */
void malloc_zone_print(malloc_zone_t *zone, boolean_t verbose);
void malloc_zone_print_ptr_info(void *ptr);
void malloc_zone_log(malloc_zone_t *zone, void *address);
void malloc_make_purgeable(void *ptr);
int malloc_make_nonpurgeable(void *ptr);
boolean_t malloc_zone_enable_discharge_checking(malloc_zone_t *zone);
void malloc_zone_disable_discharge_checking(malloc_zone_t *zone);
void malloc_zone_discharge(malloc_zone_t *zone, void *memory);
void malloc_printf(const char *fmt, ...);
malloc_zone_t *malloc_default_purgeable_zone(void);

#endif
