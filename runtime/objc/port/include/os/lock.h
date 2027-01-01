/* Tirol R01 port shim (original): os_unfair_lock for libobjc.
   os_unfair_lock_lock/trylock/unlock come from L06 (runtime/libpthread): the
   lock word is 0 when free, else the owner's thread port (TSD slot 3, bit 0
   set) with bit 0 cleared once a waiter sleeps; waits are K01 __ulock calls.
   The assert and recursive-lock entry points are port/src/lock.c. */
#ifndef _TIROL_OS_LOCK_H
#define _TIROL_OS_LOCK_H
#include <stdint.h>
#include <stdbool.h>
#include <_tirol_cdefs.h>
#define OS_UNFAIR_LOCK_AVAILABILITY
typedef struct os_unfair_lock_s { uint32_t _os_unfair_lock_opaque; } os_unfair_lock, *os_unfair_lock_t;
#ifdef __cplusplus
#define OS_UNFAIR_LOCK_INIT (os_unfair_lock{0})
#else
#define OS_UNFAIR_LOCK_INIT ((os_unfair_lock){0})
#endif
__BEGIN_DECLS
void os_unfair_lock_lock(os_unfair_lock_t);
bool os_unfair_lock_trylock(os_unfair_lock_t);
void os_unfair_lock_unlock(os_unfair_lock_t);
void os_unfair_lock_assert_owner(const os_unfair_lock *);
void os_unfair_lock_assert_not_owner(const os_unfair_lock *);
__END_DECLS
#endif
