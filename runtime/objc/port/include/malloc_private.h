/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_MALLOC_PRIVATE_H
#define _TIROL_MALLOC_PRIVATE_H
#include <malloc/malloc.h>
__BEGIN_DECLS
typedef uint64_t malloc_zone_malloc_options_t;
#define MALLOC_ZONE_MALLOC_OPTION_NONE 0
#define MALLOC_ZONE_MALLOC_OPTION_CLEAR 0x1
#define MALLOC_ZONE_MALLOC_DEFAULT_ALIGN 16
void *malloc_zone_malloc_with_options(malloc_zone_t *, size_t, size_t, malloc_zone_malloc_options_t);
__END_DECLS
#endif
