/* SPDX-License-Identifier: Apache-2.0
 * X02 mini-ffi: the subset of the libffi API that libwayland's
 * connection.c uses (wl_closure_invoke).  Original code, not libffi.
 * Supports void-returning calls whose arguments are sint32, uint32 or
 * pointer, on arm64 Darwin (Apple arm64 ABI: 8 register args, stack args
 * packed at natural alignment), AArch64 AAPCS64 and x86_64 SysV (stack
 * args in 8-byte slots).  Anything else returns FFI_BAD_TYPEDEF.
 */
#ifndef X02_MINI_FFI_H
#define X02_MINI_FFI_H

#include <stddef.h>

typedef enum { FFI_OK = 0, FFI_BAD_TYPEDEF, FFI_BAD_ABI, FFI_BAD_ARGTYPE } ffi_status;
typedef enum { FFI_FIRST_ABI = 0, FFI_DEFAULT_ABI = 1, FFI_LAST_ABI } ffi_abi;

typedef struct ffi_type {
	size_t size;
	unsigned short alignment;
	unsigned short kind; /* X02_FFI_KIND_* */
} ffi_type;

#define X02_FFI_KIND_VOID 0
#define X02_FFI_KIND_SINT32 1
#define X02_FFI_KIND_UINT32 2
#define X02_FFI_KIND_POINTER 3

extern ffi_type ffi_type_void, ffi_type_sint32, ffi_type_uint32, ffi_type_pointer;

typedef struct {
	ffi_abi abi;
	unsigned nargs;
	ffi_type **arg_types;
	ffi_type *rtype;
} ffi_cif;

ffi_status ffi_prep_cif(ffi_cif *cif, ffi_abi abi, unsigned int nargs,
			ffi_type *rtype, ffi_type **atypes);
void ffi_call(ffi_cif *cif, void (*fn)(void), void *rvalue, void **avalue);

/* Layout rules, exposed for tests. */
#define X02_FFI_MAX_STACK_WORDS 16
struct x02_ffi_frame {
	unsigned long long regs[8];
	unsigned long long stack[X02_FFI_MAX_STACK_WORDS];
	int nstack_bytes;
};
enum x02_ffi_rules { X02_FFI_DARWIN_ARM64, X02_FFI_AAPCS64, X02_FFI_SYSV_X86_64 };
/* Fills frame; returns 0, or -1 if the arguments do not fit. */
int x02_ffi_layout(enum x02_ffi_rules rules, unsigned nargs, ffi_type **types,
		   void **values, struct x02_ffi_frame *frame, int *offsets);

#endif
