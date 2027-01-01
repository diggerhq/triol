/* SPDX-License-Identifier: Apache-2.0 */
/* Tirol original (L05): replaces a Libc file the I01 import excludes. */
#ifndef _WCTYPE_T
#define _WCTYPE_T
#include <_types.h>
typedef __darwin_wctype_t wctype_t;
#endif
