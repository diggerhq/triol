/* Original host shim (Apache-2.0) for building the fetched Darwin-carried
 * FreeBSD rune loader on Linux. In-memory rune locale types, written from the
 * public field names the loader uses; not Darwin's header. */
#ifndef TIROL_SHIM_RUNETYPE_H
#define TIROL_SHIM_RUNETYPE_H
#include <stdint.h>
#include <stddef.h>
typedef int32_t __darwin_rune_t;
typedef int __ct_rune_t;
typedef int __darwin_ct_rune_t;
typedef uint32_t __uint32_t;
typedef size_t __darwin_size_t;
#define _CACHED_RUNES (1 << 8)
typedef struct { __darwin_rune_t __min, __max, __map; __uint32_t *__types; } _RuneEntry;
typedef struct { int __nranges; _RuneEntry *__ranges; } _RuneRange;
typedef struct { char __name[14]; __uint32_t __mask; } _RuneCharClass;
typedef struct {
	char __magic[8];
	char __encoding[32];
	__darwin_rune_t (*__sgetrune)(const char *, __darwin_size_t, char const **);
	int (*__sputrune)(__darwin_rune_t, char *, __darwin_size_t, char **);
	__darwin_rune_t __invalid_rune;
	__uint32_t __runetype[_CACHED_RUNES];
	__darwin_rune_t __maplower[_CACHED_RUNES];
	__darwin_rune_t __mapupper[_CACHED_RUNES];
	_RuneRange __runetype_ext, __maplower_ext, __mapupper_ext;
	void *__variable;
	int __variable_len;
	int __ncharclasses;
	_RuneCharClass *__charclasses;
} _RuneLocale;
#define _RUNE_MAGIC_A "RuneMagA"
extern _RuneLocale _DefaultRuneLocale;
#endif
