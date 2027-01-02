/* Tirol R01 (original): Rosetta trap SPI; absent on Tirol (weak, never called
   because rosetta_is_current_process_translated is absent too). */
#ifndef _TIROL_ROSETTA_TRAPS_H
#define _TIROL_ROSETTA_TRAPS_H
#include <Rosetta/Rosetta.h>
#include <mach/mach.h>
__BEGIN_DECLS
extern kern_return_t objc_thread_get_rip(thread_act_t, uint64_t *) __attribute__((weak_import));
__END_DECLS
#endif
