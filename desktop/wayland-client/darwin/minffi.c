/* SPDX-License-Identifier: Apache-2.0
 * X02 mini-ffi.  See include/ffi.h.  Calls are made through a fixed
 * prototype of 8 register words plus X02_FFI_MAX_STACK_WORDS stack words
 * (only 6 register words are used on x86_64); the outgoing stack words are
 * pre-packed with the target ABI's rules, so the callee finds each argument
 * where its own prototype expects it.  Extra trailing words are harmless:
 * on all supported ABIs the caller owns and pops the argument area.
 */
#include <stdint.h>
#include <string.h>
#include "ffi.h"

ffi_type ffi_type_void = { 1, 1, X02_FFI_KIND_VOID };
ffi_type ffi_type_sint32 = { 4, 4, X02_FFI_KIND_SINT32 };
ffi_type ffi_type_uint32 = { 4, 4, X02_FFI_KIND_UINT32 };
ffi_type ffi_type_pointer = { sizeof(void *), sizeof(void *), X02_FFI_KIND_POINTER };

ffi_status
ffi_prep_cif(ffi_cif *cif, ffi_abi abi, unsigned int nargs,
	     ffi_type *rtype, ffi_type **atypes)
{
	unsigned i;

	if (abi != FFI_DEFAULT_ABI)
		return FFI_BAD_ABI;
	if (rtype->kind != X02_FFI_KIND_VOID)
		return FFI_BAD_TYPEDEF;
	for (i = 0; i < nargs; i++)
		if (atypes[i]->kind == X02_FFI_KIND_VOID)
			return FFI_BAD_ARGTYPE;
	cif->abi = abi;
	cif->nargs = nargs;
	cif->arg_types = atypes;
	cif->rtype = rtype;
	return FFI_OK;
}

static unsigned long long
load(ffi_type *t, void *p)
{
	switch (t->kind) {
	case X02_FFI_KIND_SINT32: return (unsigned long long)(long long)*(int32_t *)p;
	case X02_FFI_KIND_UINT32: return *(uint32_t *)p;
	default: return (unsigned long long)(uintptr_t)*(void **)p;
	}
}

int
x02_ffi_layout(enum x02_ffi_rules rules, unsigned nargs, ffi_type **types,
	       void **values, struct x02_ffi_frame *f, int *offsets)
{
	unsigned nregs = rules == X02_FFI_SYSV_X86_64 ? 6 : 8;
	unsigned i, r = 0;
	int off = 0;
	unsigned char *stack = (unsigned char *)f->stack;

	memset(f, 0, sizeof *f);
	for (i = 0; i < nargs; i++) {
		unsigned long long v = load(types[i], values[i]);
		int size, align;

		if (types[i]->kind == X02_FFI_KIND_VOID)
			return -1;
		if (r < nregs) {
			f->regs[r++] = v;
			if (offsets)
				offsets[i] = -1 - (int)(r - 1);
			continue;
		}
		if (rules == X02_FFI_DARWIN_ARM64) {
			size = (int)types[i]->size;
			align = types[i]->alignment;
		} else {
			size = 8;
			align = 8;
		}
		off = (off + align - 1) & ~(align - 1);
		if (off + size > (int)sizeof f->stack)
			return -1;
		if (size == 4) {
			uint32_t w = (uint32_t)v;
			memcpy(stack + off, &w, 4);
		} else {
			memcpy(stack + off, &v, 8);
		}
		if (offsets)
			offsets[i] = off;
		off += size;
	}
	f->nstack_bytes = off;
	return 0;
}

typedef unsigned long long W;
typedef void (*call_fn)(W, W, W, W, W, W, W, W,
			W, W, W, W, W, W, W, W, W, W, W, W, W, W, W, W);
typedef void (*call_fn6)(W, W, W, W, W, W,
			 W, W, W, W, W, W, W, W, W, W, W, W, W, W, W, W);

void
ffi_call(ffi_cif *cif, void (*fn)(void), void *rvalue, void **avalue)
{
	struct x02_ffi_frame f;
	const W *s = f.stack;
	(void)rvalue;

#if defined(__aarch64__) && defined(__APPLE__)
	if (x02_ffi_layout(X02_FFI_DARWIN_ARM64, cif->nargs, cif->arg_types, avalue, &f, NULL) < 0)
		__builtin_trap();
#elif defined(__aarch64__)
	if (x02_ffi_layout(X02_FFI_AAPCS64, cif->nargs, cif->arg_types, avalue, &f, NULL) < 0)
		__builtin_trap();
#elif defined(__x86_64__)
	if (x02_ffi_layout(X02_FFI_SYSV_X86_64, cif->nargs, cif->arg_types, avalue, &f, NULL) < 0)
		__builtin_trap();
	((call_fn6)fn)(f.regs[0], f.regs[1], f.regs[2], f.regs[3], f.regs[4], f.regs[5],
		       s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
		       s[8], s[9], s[10], s[11], s[12], s[13], s[14], s[15]);
	return;
#else
#error "X02 mini-ffi: unsupported target"
#endif
#if defined(__aarch64__)
	((call_fn)fn)(f.regs[0], f.regs[1], f.regs[2], f.regs[3],
		      f.regs[4], f.regs[5], f.regs[6], f.regs[7],
		      s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
		      s[8], s[9], s[10], s[11], s[12], s[13], s[14], s[15]);
#endif
}
