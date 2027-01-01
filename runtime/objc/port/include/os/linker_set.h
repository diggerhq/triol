/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_OS_LINKER_SET_H
#define _TIROL_OS_LINKER_SET_H
#include <stdint.h>
#include <mach-o/loader.h>
#include <mach-o/getsect.h>
#include <mach-o/ldsyms.h>
/* Walks __DATA,<set> of the image holding this code (libobjc itself); _pvar is
   declared by the caller, as with the Darwin macro. */
#define LINKER_SET_FOREACH(_pvar, _type, _set) \
    for (unsigned long __tirol_ls_size = 0, __tirol_ls_once = 1; __tirol_ls_once; __tirol_ls_once = 0) \
    for (_type __tirol_ls_begin = (_type)getsectiondata((const struct mach_header_64 *)&_mh_dylib_header, "__DATA", _set, &__tirol_ls_size); \
         __tirol_ls_once; __tirol_ls_once = 0) \
    for (_pvar = __tirol_ls_begin; \
         __tirol_ls_begin && (uintptr_t)_pvar < (uintptr_t)__tirol_ls_begin + __tirol_ls_size; _pvar++)
#endif
