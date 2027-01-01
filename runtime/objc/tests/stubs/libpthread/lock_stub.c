/* STUB of L06 (runtime/libpthread) os_unfair_lock, for R01 host tests only
   (original, Apache-2.0). Same lock word as L06: 0 free, else the owner's
   thread port (bit 0 set). Single-threaded: the test switches the "current
   thread" with stub_set_self_port; a lock that would block reports
   "deadlock" instead of sleeping. Listed under "## Stubs" in the R01 PR. */
#include <stdint.h>
#include <stdbool.h>
#include <os/lock.h>

static uint32_t s_port = 0x103;
void stub_set_self_port(uint32_t p) { s_port = p; }
uint32_t tirol_self_port(void) { return s_port; }
void test_fail(const char *what);

void os_unfair_lock_lock(os_unfair_lock_t l) {
    if (l->_os_unfair_lock_opaque != 0) test_fail("deadlock");
    l->_os_unfair_lock_opaque = s_port;
}
bool os_unfair_lock_trylock(os_unfair_lock_t l) {
    if (l->_os_unfair_lock_opaque != 0) return false;
    l->_os_unfair_lock_opaque = s_port;
    return true;
}
void os_unfair_lock_unlock(os_unfair_lock_t l) {
    if (l->_os_unfair_lock_opaque == 0) test_fail("unlock_free_lock");
    l->_os_unfair_lock_opaque = 0;
}
