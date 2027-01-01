/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _TIROL_RUNETYPE_H
#define _TIROL_RUNETYPE_H
#include <_tirol/types.h>
__TIROL_BEGIN
typedef struct { __darwin_rune_t __min, __max, __map; __uint32_t *__types; } _RuneEntry;
typedef struct { int __nranges; _RuneEntry *__ranges; } _RuneRange;
typedef struct { char __name[14]; __uint32_t __mask; } _RuneCharClass;
/* Layout matters: libc++ reads __runetype (offset 60) as the classic ctype table. */
typedef struct {
  char __magic[8];
  char __encoding[32];
  __darwin_rune_t (*__sgetrune)(const char *, __darwin_size_t, char const **);
  int (*__sputrune)(__darwin_rune_t, char *, __darwin_size_t, char **);
  __darwin_rune_t __invalid_rune;
  __uint32_t __runetype[256];
  __darwin_rune_t __maplower[256];
  __darwin_rune_t __mapupper[256];
  _RuneRange __runetype_ext;
  _RuneRange __maplower_ext;
  _RuneRange __mapupper_ext;
  void *__variable;
  int __variable_len;
  int __ncharclasses;
  _RuneCharClass *__charclasses;
} _RuneLocale;
extern _RuneLocale _DefaultRuneLocale;
extern _RuneLocale *_CurrentRuneLocale;
_Static_assert(__builtin_offsetof(_RuneLocale, __runetype) == 60, "runetype offset");
__TIROL_END
#endif
