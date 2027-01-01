/* SPDX-License-Identifier: Apache-2.0 */
/* Tirol original (L05): replaces a Libc file the I01 import excludes. */
/*
 * Linker sets: pointers collected by the static linker into one section
 * of the main executable, then walked at run time. Only the user-space
 * interface libdarwin uses is provided: LINKER_SET_ENTRY and
 * LINKER_SET_FOREACH (plus the object-scoped form).
 */
#ifndef _TIROL_OS_LINKER_SET_H_
#define _TIROL_OS_LINKER_SET_H_
#include <stddef.h>
#include <stdint.h>
#include <mach-o/loader.h>
#include <mach-o/getsect.h>
#include <crt_externs.h>

#if defined(__LP64__) && !defined(__x86_64__)
#define _TIROL_LS_SEG "__DATA_CONST"
#define _TIROL_LS_PACK
#else
#define _TIROL_LS_SEG "__DATA"
#define _TIROL_LS_PACK __attribute__((packed))
#endif

struct linker_set_entry { void *ptr; } _TIROL_LS_PACK;

#define _TIROL_LS_STR(x) #x
#define _TIROL_LS_SECT(set) _TIROL_LS_SEG "," _TIROL_LS_STR(set)

#define LINKER_SET_ENTRY(set, sym) \
	const struct linker_set_entry __tirol_ls_##set##_##sym \
	__attribute__((section(_TIROL_LS_SECT(set)), used)) = { (void *)&sym }

#ifdef __LP64__
typedef struct mach_header_64 _tirol_ls_header_t;
#else
typedef struct mach_header _tirol_ls_header_t;
#endif

/* Start and end of set in the image at hdr (slid); NULL when it is absent. */
static inline void **
_tirol_ls_bounds(const _tirol_ls_header_t *hdr, const char *set, void ***end)
{
	unsigned long len = 0;
	char *p = (char *)getsectiondata(hdr, _TIROL_LS_SEG, set, &len);
	*end = p ? (void **)(p + len) : NULL;
	return (void **)p;
}

#define LINKER_SET_OBJECT_FOREACH(hdr, pvar, cast, set) \
	for (void **__tirol_end, **__tirol_it = \
	         _tirol_ls_bounds((const _tirol_ls_header_t *)(hdr), _TIROL_LS_STR(set), &__tirol_end); \
	     __tirol_it != NULL && __tirol_it < __tirol_end && \
	         ((pvar = (cast)__tirol_it), 1); \
	     __tirol_it++)

#define LINKER_SET_FOREACH(pvar, cast, set) \
	LINKER_SET_OBJECT_FOREACH(_NSGetMachExecuteHeader(), pvar, cast, set)

#endif /* _TIROL_OS_LINKER_SET_H_ */
