/* SPDX-License-Identifier: Apache-2.0 */
/* Tirol original (L05): replaces a Libc file the I01 import excludes. */
#ifndef _LOCALE_T
#define _LOCALE_T
#include <_bounds.h>
_LIBC_SINGLE_BY_DEFAULT()
/* Opaque handle; the structure is private to xlocale. */
typedef struct _xlocale *locale_t;
#endif
