/* SPDX-License-Identifier: Apache-2.0 */
/* Tirol original (L05): replaces a Libc file the I01 import excludes. */
/*
 * Darwin has no program break. brk() always fails with ENOMEM; sbrk()
 * hands out bytes from one fixed region reserved on first use and never
 * gives them back. sbrk(0) (or a negative size) reports the current end.
 */
#include <errno.h>
#include <stdint.h>
#include <unistd.h>
#include <mach/mach.h>
#include <mach/vm_statistics.h>

#define TIROL_SBRK_REGION (4u << 20)

static vm_address_t tirol_brk_next;
static vm_size_t tirol_brk_left;
static int tirol_brk_ready;

static int
tirol_brk_reserve(void)
{
	vm_address_t base = 0;
	kern_return_t kr = vm_allocate(mach_task_self(), &base, TIROL_SBRK_REGION,
	    VM_FLAGS_ANYWHERE | VM_MAKE_TAG(VM_MEMORY_SBRK));
	if (kr != KERN_SUCCESS)
		return -1;
	tirol_brk_next = base;
	tirol_brk_left = TIROL_SBRK_REGION;
	return 0;
}

void *
sbrk(int incr)
{
	if (!tirol_brk_ready) {
		tirol_brk_ready = 1;
		if (tirol_brk_reserve() != 0) {
			errno = ENOMEM;
			return (void *)-1;
		}
	}
	if (tirol_brk_next == 0) {
		errno = ENOMEM;
		return (void *)-1;
	}
	if (incr <= 0)
		return (void *)tirol_brk_next;
	if ((vm_size_t)incr > tirol_brk_left) {
		errno = ENOMEM;
		return (void *)-1;
	}
	void *old = (void *)tirol_brk_next;
	tirol_brk_next += (vm_size_t)incr;
	tirol_brk_left -= (vm_size_t)incr;
	return old;
}

void *
brk(const void *addr)
{
	(void)addr;
	errno = ENOMEM;
	return (void *)-1;
}
