/* Original host shim (Apache-2.0): the minimum of xlocale the fetched rune
 * loader and lookup files need, with glibc's locale_t kept out of the way. */
#ifndef TIROL_SHIM_XLOCALE_PRIVATE_H
#define TIROL_SHIM_XLOCALE_PRIVATE_H
#include <ctype.h>
#include <locale.h>
#include <stdio.h>
#include <errno.h>
#include <sys/stat.h>
#include <endian.h>
#include "runetype.h"
#define locale_t tirol_locale_t
#define __FBSDID(x)
#define __private_extern__
#ifndef EFTYPE
#define EFTYPE 79 /* Darwin's value; Linux has none */
#endif
#define __DARWIN_LITTLE_ENDIAN 1234
#define __DARWIN_BIG_ENDIAN 4321
#if __BYTE_ORDER == __LITTLE_ENDIAN
#define __DARWIN_BYTE_ORDER __DARWIN_LITTLE_ENDIAN
#else
#define __DARWIN_BYTE_ORDER __DARWIN_BIG_ENDIAN
#endif
#define _fstat fstat
struct xlocale_refcounted { int retain_count; void (*destructor)(void *); };
struct xlocale_component { struct xlocale_refcounted header; };
struct xlocale_ctype {
	struct xlocale_component header;
	_RuneLocale *_CurrentRuneLocale;
	size_t __datasize;
};
struct _xlocale { struct xlocale_ctype *ctype; };
typedef struct _xlocale *tirol_locale_t;
tirol_locale_t __current_locale(void);
#define NORMALIZE_LOCALE(l) do { if ((l) == NULL) (l) = __current_locale(); } while (0)
#define XLOCALE_CTYPE(l) ((l)->ctype)
#endif
