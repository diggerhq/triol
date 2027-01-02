/* SPDX-License-Identifier: Apache-2.0 */
/* Tirol original (L05): replaces a Libc file the I01 import excludes. */
#ifndef _INTMAX_T
#define _INTMAX_T
#if defined(__INTMAX_TYPE__)
typedef __INTMAX_TYPE__ intmax_t;
#elif defined(__LP64__)
typedef long intmax_t;
#else
typedef long long intmax_t;
#endif
#endif
