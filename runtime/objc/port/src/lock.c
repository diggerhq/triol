/* Tirol R01 port (original code, Apache-2.0): the libplatform lock entry
   points libobjc uses beyond L06's os_unfair_lock_lock/trylock/unlock.
   Ownership follows L06's lock word: (word | 1) == the caller's thread port.
   The recursive lock keeps its depth in ourl_count, touched only by the owner. */
#include <stdbool.h>
#include <os/lock_private.h>
#include "tirol_objc_port.h"

static bool owned(const os_unfair_lock *l) {
    uint32_t w = __atomic_load_n(&l->_os_unfair_lock_opaque, __ATOMIC_RELAXED);
    return w != 0 && (w | 1u) == tirol_self_port();
}

void os_unfair_lock_lock_with_options(os_unfair_lock_t l, os_unfair_lock_options_t o) {
    (void)o; /* spin/data-synchronization hints carry no semantics */
    os_unfair_lock_lock(l);
}

void os_unfair_lock_assert_owner(const os_unfair_lock *l) {
    if (!owned(l)) tirol_objc_unsupported("objc_lock_not_owner");
}
void os_unfair_lock_assert_not_owner(const os_unfair_lock *l) {
    if (owned(l)) tirol_objc_unsupported("objc_lock_owner");
}

void os_unfair_recursive_lock_lock_with_options(os_unfair_recursive_lock_t l,
                                                os_unfair_lock_options_t o) {
    if (owned(&l->ourl_lock)) { l->ourl_count++; return; }
    os_unfair_lock_lock_with_options(&l->ourl_lock, o);
}

bool os_unfair_recursive_lock_trylock(os_unfair_recursive_lock_t l) {
    if (owned(&l->ourl_lock)) { l->ourl_count++; return true; }
    return os_unfair_lock_trylock(&l->ourl_lock);
}

void os_unfair_recursive_lock_unlock(os_unfair_recursive_lock_t l) {
    if (!owned(&l->ourl_lock)) tirol_objc_unsupported("objc_rlock_not_owner");
    if (l->ourl_count) { l->ourl_count--; return; }
    os_unfair_lock_unlock(&l->ourl_lock);
}

/* objc's exception path: unlock if held, report whether it was. */
bool os_unfair_recursive_lock_tryunlock4objc(os_unfair_recursive_lock_t l) {
    if (!owned(&l->ourl_lock)) return false;
    os_unfair_recursive_lock_unlock(l);
    return true;
}

bool os_unfair_recursive_lock_owned(os_unfair_recursive_lock_t l) {
    return owned(&l->ourl_lock);
}

/* After fork the child is single-threaded; Tirol has no fork (K01), so this
   only resets the word, as libplatform does. */
void os_unfair_recursive_lock_unlock_forked_child(os_unfair_recursive_lock_t l) {
    l->ourl_count = 0;
    __atomic_store_n(&l->ourl_lock._os_unfair_lock_opaque, 0, __ATOMIC_RELEASE);
}
