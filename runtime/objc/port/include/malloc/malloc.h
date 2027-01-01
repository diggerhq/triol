/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_MALLOC_MALLOC_H
#define _TIROL_MALLOC_MALLOC_H
#include <stddef.h>
#include <stdint.h>
#include <_tirol_cdefs.h>
__BEGIN_DECLS
typedef struct _malloc_zone_t malloc_zone_t;
malloc_zone_t *malloc_default_zone(void);
malloc_zone_t *malloc_zone_from_ptr(const void *);
void *malloc_zone_malloc(malloc_zone_t *, size_t);
void *malloc_zone_calloc(malloc_zone_t *, size_t, size_t);
void *malloc_zone_realloc(malloc_zone_t *, void *, size_t);
void malloc_zone_free(malloc_zone_t *, void *);
unsigned malloc_zone_batch_malloc(malloc_zone_t *, size_t, void **, unsigned);
void malloc_zone_batch_free(malloc_zone_t *, void **, unsigned);
size_t malloc_size(const void *);
size_t malloc_good_size(size_t);
__END_DECLS
#endif
