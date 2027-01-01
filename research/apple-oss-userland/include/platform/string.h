// Original declarations for the generic string probe only.
#include <stddef.h>
#define _PLATFORM_OPTIMIZED_MEMCMP 0
#define _PLATFORM_OPTIMIZED_STRCMP 0
#define VARIANT_STATIC 0
int _platform_memcmp(const void *, const void *, size_t);
int _platform_strcmp(const char *, const char *);
#define _PLATFORM_OPTIMIZED_STRLEN 0
size_t _platform_strlen(const char *);
