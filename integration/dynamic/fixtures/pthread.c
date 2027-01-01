// C06-1. Link with the unmodified L06 sources in #352's disposable stage.
#include "internal.h"

extern void __pthread_init(void);

static int main_probe(void) {
    unsigned long long id;
    int err;
    pthread_t self = pthread_self();
    unsigned port = pthread_mach_thread_np(self);
    if (!port || port != l06_mach(MACH_THREAD_SELF_TRAP, 0)) return 2;
    if (pthread_threadid_np(self, &id) || !id ||
        id != l06_sys(SYS_THREAD_SELFID, 0, 0, 0, 0, 0, 0, &err) || err) return 3;
    // workq_open depends on the registration surviving across traps.
    if (l06_sys(367, 0, 0, 0, 0, 0, 0, &err) || err) return 4;
    unsigned word = 1;
    if (l06_sys(SYS_ULOCK_WAIT, 1, (u64)&word, 0, 0, 0, 0, &err) || err) return 5;
    l06_sys(SYS_ULOCK_WAKE, 1, (u64)&word, 0, 0, 0, 0, &err);
    if (err != ENOENT) return 6;
    if (l06_sys(544, 1, (u64)&word, 0, 0, 0, 0, &err) || err) return 7;
    if (l06_sys(368, 0x10, 0, 0, 0, 0, 0, &err) || err) return 8;
    l06_sys(SYS_BSDTHREAD_CREATE, 0, 0, 0, 0, PTHREAD_START_CUSTOM, 0, &err);
    if (err != ENOMEM) return 9;
    return 37;
}

void start(u64 mode) {
    if (mode == 1) l06_sys(999, 0, 0, 0, 0, 0, 0, 0);
    __pthread_init();
    int result = main_probe();
    if (result == 37) {
        unsigned word = 0;
        if (mode == 2) l06_sys(SYS_BSDTHREAD_TERMINATE, 0, 0, 0, 0, 0, 0, 0);
        if (mode == 3) l06_sys(SYS_ULOCK_WAIT, 1, (u64)&word, 0, 0, 0, 0, 0);
        if (mode == 4) l06_sys(368, 0x20, 0, 1, 0, 0, 0, 0);
    }
    l06_sys(SYS_EXIT, result, 0, 0, 0, 0, 0, 0);
    __builtin_trap();
}
