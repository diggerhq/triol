/* Tirol R01 (original): XNU task restartable ranges (Mach SPI). */
#ifndef _TIROL_KERN_RESTARTABLE_H
#define _TIROL_KERN_RESTARTABLE_H
#include <mach/mach.h>
__BEGIN_DECLS
typedef struct { mach_vm_address_t location; unsigned short length, recovery_offs; unsigned int flags; } task_restartable_range_t;
kern_return_t task_restartable_ranges_register(task_t, task_restartable_range_t *, mach_msg_type_number_t);
kern_return_t task_restartable_ranges_synchronize(task_t);
__END_DECLS
#endif
