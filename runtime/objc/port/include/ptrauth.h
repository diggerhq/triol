/* Tirol R01 (original): Tirol's arm64 (not arm64e) profile has no pointer
   authentication. clang's <ptrauth.h> supplies no-op intrinsics for that case
   but leaves out some Objective-C qualifier macros; they are empty here. */
#ifndef _TIROL_PTRAUTH_H
#define _TIROL_PTRAUTH_H
#include_next <ptrauth.h>
#if __clang_major__ < 20
/* clang 19's <ptrauth.h> predates these keys; values as in clang 20+. */
#define ptrauth_key_init_fini_pointer ptrauth_key_process_independent_code
#define ptrauth_key_method_list_pointer ptrauth_key_process_independent_data
#define ptrauth_key_objc_class_ro_pointer ptrauth_key_process_independent_data
#define ptrauth_key_objc_isa_pointer ptrauth_key_process_independent_data
#define ptrauth_key_objc_sel_pointer ptrauth_key_process_dependent_data
#define ptrauth_key_objc_super_pointer ptrauth_key_process_independent_data
#endif
#ifndef __ptrauth_objc_method_list_imp
#define __ptrauth_objc_method_list_imp
#endif
#ifndef __ptrauth_objc_method_list_pointer
#define __ptrauth_objc_method_list_pointer
#endif
#ifndef __ptrauth_objc_sel
#define __ptrauth_objc_sel
#endif
#ifndef __ptrauth_objc_class_ro
#define __ptrauth_objc_class_ro
#endif
#ifndef __ptrauth_objc_isa_pointer
#define __ptrauth_objc_isa_pointer
#endif
#ifndef __ptrauth_objc_isa_uintptr
#define __ptrauth_objc_isa_uintptr
#endif
#ifndef __ptrauth_objc_super_pointer
#define __ptrauth_objc_super_pointer
#endif
#ifndef __ptrauth_cxx_vtable_pointer
#define __ptrauth_cxx_vtable_pointer
#endif
#ifndef __ptrauth_restricted_intptr
#define __ptrauth_restricted_intptr(key, addr, disc)
#endif
#ifndef ptrauth_function_pointer_type_discriminator
#define ptrauth_function_pointer_type_discriminator(__type) ((ptrauth_extra_data_t)0)
#endif
#ifndef __ptrauth
#define __ptrauth(key, addr, disc)
#endif
#endif
