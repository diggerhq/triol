// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <mach/mach.h>
extern const int VM_MEMORY_OS_ALLOC_ONCE, VM_FLAGS_ANYWHERE, VM_PROT_DEFAULT;
extern const int VM_PROT_ALL, VM_INHERIT_DEFAULT;
#define VM_MAKE_TAG(t) ((unsigned)(t) << 24)
#define MEMORY_OBJECT_NULL MACH_PORT_NULL
#define FALSE 0
kern_return_t mach_vm_map(mach_port_t, mach_vm_address_t *, mach_vm_size_t,
    mach_vm_offset_t, int, mach_port_t, memory_object_offset_t, boolean_t, int, int, int);
