// SPDX-License-Identifier: Apache-2.0
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <malloc/malloc.h>
#include <sys/mman.h>
#include <mach/mach_types.h>
#include <mach/error.h>
#include <mach/mach_init.h>
extern kern_return_t vm_deallocate(vm_map_t, vm_address_t, vm_size_t);
static inline mach_port_t _platform_mach_task_self(void) { return mach_task_self(); }
