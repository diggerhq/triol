/* Original host shim (Apache-2.0): the minimum of Darwin's xlocale that the
 * fetched collate.c, wcscoll.c and strxfrm.c need to build on a Linux host,
 * with glibc's locale_t kept out of the way. Not Darwin code. */
#ifndef TIROL_SHIM_XLOCALE_PRIVATE_H
#define TIROL_SHIM_XLOCALE_PRIVATE_H
#include <locale.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include <errno.h>
#include <limits.h>
#include <sys/stat.h>
#include <endian.h>
#define locale_t tirol_locale_t
/* glibc declares these with its own locale_t; the Darwin copies get new names. */
#define wcscoll_l darwin_wcscoll_l
#define wcscoll darwin_wcscoll
#define strxfrm_l darwin_strxfrm_l
#define strxfrm darwin_strxfrm
#define strcoll_l darwin_strcoll_l
#define strcoll darwin_strcoll
#define MAX(a, b) ((a) > (b) ? (a) : (b))
#define mbsrtowcs_l darwin_mbsrtowcs_l
#define mbstowcs_l darwin_mbstowcs_l
#define mbrtowc_l darwin_mbrtowc_l
#define iswlower_l darwin_iswlower_l
#define towlower_l darwin_towlower_l
#define __FBSDID(x)
#define __private_extern__
#define __dead2 __attribute__((__noreturn__))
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
#define __darwin_wchar_t wchar_t
#define __darwin_mbstate_t mbstate_t
#define COLL_WEIGHTS_MAX 10 /* Darwin's collate.h raises it to 10 anyway */
#define ENCODING_LEN 31
#define XLOCALE_DEF_VERSION_LEN 12
#define _fstat fstat
#define _close close
#define _write write
#define _getprogname() "darwin-harness"
#define _LDP_LOADED 0
#define _LDP_ERROR (-1)
#define _LDP_CACHE 1
struct xlocale_refcounted { int retain_count; void (*destructor)(void *); };
struct xlocale_component {
	struct xlocale_refcounted header;
	char locale[ENCODING_LEN + 1];
	char version[XLOCALE_DEF_VERSION_LEN];
};
#define XLC_COLLATE 0
struct _xlocale { struct xlocale_refcounted header; void *components[1]; int utf8; };
typedef struct _xlocale *tirol_locale_t;
extern struct _xlocale __global_locale;
tirol_locale_t __current_locale(void);
#define LC_C_LOCALE ((tirol_locale_t)NULL)
#define NORMALIZE_LOCALE(l) do { if ((l) == NULL) (l) = __current_locale(); } while (0)
#define XLOCALE_COLLATE(l) ((struct xlocale_collate *)(l)->components[XLC_COLLATE])
#define xlocale_retain(p) ((void)(p))
#define xlocale_release(p) ((void)(p))
int __open_path_locale(const char *subpath);
size_t mbsrtowcs_l(wchar_t *, const char **, size_t, mbstate_t *, tirol_locale_t);
size_t mbstowcs_l(wchar_t *, const char *, size_t, tirol_locale_t);
size_t mbrtowc_l(wchar_t *, const char *, size_t, mbstate_t *, tirol_locale_t);
int wcscoll_l(const wchar_t *, const wchar_t *, tirol_locale_t);
/* Darwin libc functions collate.c calls with no header of its own here; all
 * three are defined in host/darwin_harness.c. Without these prototypes C99+
 * compilers treat them as implicit int (clang errors; gcc truncates the
 * pointer reallocf returns). */
#include <wctype.h>
void *reallocf(void *, size_t);
int iswlower_l(wint_t, tirol_locale_t);
wint_t towlower_l(wint_t, tirol_locale_t);
#endif
