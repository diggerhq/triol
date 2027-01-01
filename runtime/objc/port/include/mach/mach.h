/* Tirol R01 (original): Mach user API subset libobjc uses. Numbers and
   layouts are public ABI facts; the guest implementation is libsystem_kernel
   (L04) over the Tirol kernel's Mach traps. */
#ifndef _TIROL_MACH_MACH_H
#define _TIROL_MACH_MACH_H
#include <stdint.h>
#include <stddef.h>
#include <_tirol_cdefs.h>
#include <mach/machine.h>
#include <mach/vm_prot.h>
#include <mach/vm_param.h>
#include <mach/message.h>
#include <mach/vm_statistics.h>
#include <libkern/OSByteOrder.h> /* via mach/ndr.h on Darwin */
__BEGIN_DECLS
typedef int kern_return_t;
typedef unsigned int natural_t;
typedef int integer_t;
typedef natural_t mach_port_name_t;
typedef mach_port_name_t mach_port_t;
typedef mach_port_t task_t, thread_t, thread_act_t, vm_map_t, task_port_t, ipc_space_t, host_t;
typedef thread_act_t *thread_act_array_t, *thread_act_port_array_t;
typedef uintptr_t vm_offset_t, vm_address_t, vm_size_t;
typedef uint64_t mach_vm_address_t, mach_vm_size_t;
typedef unsigned int vm_inherit_t;
typedef natural_t *thread_state_t;
typedef natural_t thread_state_data_t[1296];
typedef int thread_state_flavor_t;
typedef natural_t mach_msg_type_number_t;
#define MACH_PORT_NULL 0
#define MACH_PORT_DEAD ((mach_port_t)~0u)
#define MACH_PORT_VALID(n) ((n) != MACH_PORT_NULL && (n) != MACH_PORT_DEAD)
typedef int boolean_t;
#ifndef TRUE
#define TRUE 1
#define FALSE 0
#endif
#define KERN_SUCCESS 0
#define KERN_INVALID_ADDRESS 1
#define KERN_PROTECTION_FAILURE 2
#define KERN_NO_SPACE 3
#define KERN_INVALID_ARGUMENT 4
#define KERN_FAILURE 5
#define KERN_RESOURCE_SHORTAGE 6
#define KERN_NOT_SUPPORTED 46
#define VM_INHERIT_SHARE 0
#define VM_INHERIT_COPY 1
#define VM_INHERIT_NONE 2
#define VM_INHERIT_DEFAULT VM_INHERIT_COPY
#define VM_FLAGS_FIXED 0x0000
#define VM_FLAGS_ANYWHERE 0x0001
#define VM_FLAGS_OVERWRITE 0x4000
#define VM_FLAGS_RETURN_DATA_ADDR 0x100000
extern mach_port_t mach_task_self_;
#define mach_task_self() mach_task_self_
#define current_task() mach_task_self()
mach_port_t mach_thread_self(void);
kern_return_t vm_allocate(vm_map_t, vm_address_t *, vm_size_t, int);
kern_return_t vm_deallocate(vm_map_t, vm_address_t, vm_size_t);
kern_return_t vm_protect(vm_map_t, vm_address_t, vm_size_t, int, vm_prot_t);
kern_return_t vm_remap(vm_map_t, vm_address_t *, vm_size_t, vm_address_t, int, vm_map_t, vm_address_t, int, vm_prot_t *, vm_prot_t *, vm_inherit_t);
kern_return_t mach_port_deallocate(ipc_space_t, mach_port_name_t);
kern_return_t task_threads(task_t, thread_act_array_t *, mach_msg_type_number_t *);
kern_return_t thread_get_state(thread_act_t, thread_state_flavor_t, thread_state_t, mach_msg_type_number_t *);
char *mach_error_string(kern_return_t);
typedef struct { uint64_t __x[29]; uint64_t __fp, __lr, __sp, __pc; uint32_t __cpsr, __pad; } arm_thread_state64_t;
#define ARM_THREAD_STATE64 6
#define ARM_THREAD_STATE64_COUNT ((mach_msg_type_number_t)(sizeof(arm_thread_state64_t) / sizeof(uint32_t)))
#define arm_thread_state64_get_pc(ts) ((ts).__pc)
__END_DECLS
#endif
