/* SPDX-License-Identifier: Apache-2.0 */
/* Tirol original (L05): replaces a Libc file the I01 import excludes. */
#ifndef _UINTMAX_T
#define _UINTMAX_T
#if defined(__UINTMAX_TYPE__)
typedef __UINTMAX_TYPE__ uintmax_t;
#elif defined(__LP64__)
typedef unsigned long uintmax_t;
#else
typedef unsigned long long uintmax_t;
#endif
#endif
