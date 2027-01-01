/* Tirol R01 port shim (original): private os_unfair_lock options and the
   recursive lock, implemented in port/src/lock.c (linked into libobjc). */
#ifndef _TIROL_OS_LOCK_PRIVATE_H
#define _TIROL_OS_LOCK_PRIVATE_H
#include <os/lock.h>
typedef uint32_t os_unfair_lock_options_t;
#define OS_UNFAIR_LOCK_NONE 0x00000000u
#define OS_UNFAIR_LOCK_DATA_SYNCHRONIZATION 0x00010000u
#define OS_UNFAIR_LOCK_ADAPTIVE_SPIN 0x00040000u
#define OS_UNFAIR_LOCK_INLINE 1
typedef struct os_unfair_recursive_lock_s { os_unfair_lock ourl_lock; uint32_t ourl_count; } os_unfair_recursive_lock, *os_unfair_recursive_lock_t;
#ifdef __cplusplus
#define OS_UNFAIR_RECURSIVE_LOCK_INIT (os_unfair_recursive_lock{OS_UNFAIR_LOCK_INIT, 0})
#else
#define OS_UNFAIR_RECURSIVE_LOCK_INIT ((os_unfair_recursive_lock){OS_UNFAIR_LOCK_INIT, 0})
#endif
__BEGIN_DECLS
void os_unfair_lock_lock_with_options(os_unfair_lock_t, os_unfair_lock_options_t);
void os_unfair_recursive_lock_lock_with_options(os_unfair_recursive_lock_t, os_unfair_lock_options_t);
bool os_unfair_recursive_lock_trylock(os_unfair_recursive_lock_t);
void os_unfair_recursive_lock_unlock(os_unfair_recursive_lock_t);
bool os_unfair_recursive_lock_tryunlock4objc(os_unfair_recursive_lock_t);
bool os_unfair_recursive_lock_owned(os_unfair_recursive_lock_t);
void os_unfair_recursive_lock_unlock_forked_child(os_unfair_recursive_lock_t);
__END_DECLS
static inline void os_unfair_recursive_lock_lock(os_unfair_recursive_lock_t l) {
    os_unfair_recursive_lock_lock_with_options(l, OS_UNFAIR_LOCK_NONE);
}
static inline void os_unfair_lock_lock_with_options_inline(os_unfair_lock_t l, os_unfair_lock_options_t o) {
    os_unfair_lock_lock_with_options(l, o);
}
static inline void os_unfair_lock_unlock_inline(os_unfair_lock_t l) { os_unfair_lock_unlock(l); }
static inline bool os_unfair_lock_trylock_inline(os_unfair_lock_t l) { return os_unfair_lock_trylock(l); }
#endif
