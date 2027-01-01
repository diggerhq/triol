// Original Apache-2.0 probe linked against pinned L06.
#include "internal.h"
extern void __pthread_init(void);

static pthread_t threads[2];
static volatile u64 addresses[2], values[2];
static u32 gate;
static u64 mode;

static __attribute__((noreturn)) void finish(int code) {
    l06_sys(SYS_EXIT, code, 0, 0, 0, 0, 0, 0);
    __builtin_trap();
}

static void *worker(void *arg) {
    u64 i = (u64)arg;
    volatile u64 local = 41 + i;
    addresses[i] = (u64)&local;
    if (i && addresses[0] / PAGE == addresses[1] / PAGE) finish(71);
    if (pthread_self() != threads[i] ||
        pthread_mach_thread_np(threads[i]) != l06_mach(MACH_THREAD_SELF_TRAP, 0)) finish(72);
    if (mode == 2) *(volatile u64 *)((u64)threads[i] - DEFAULT_STACK - 8) = 1;
    int err;
    if (!i) {
        __asm__ volatile("msr tpidr_el0, %0\n fmov d8, %0" :: "r"(local) : "d8");
        if (l06_sys(SYS_ULOCK_WAIT, 1, (u64)&gate, 0, 0, 0, 0, &err) || err) finish(73);
        u64 tls, fp;
        __asm__ volatile("mrs %0, tpidr_el0\n fmov %1, d8" : "=r"(tls), "=r"(fp));
        if (tls != 41 || fp != 41 || pthread_self() != threads[0] || !load_acq(&gate)) finish(74);
    } else {
        if (!addresses[0]) finish(75);
        store_rel(&gate, 1);
        if (l06_sys(SYS_ULOCK_WAKE, 1, (u64)&gate, 0, 0, 0, 0, &err) || err) finish(76);
    }
    values[i] = local;
    return (void *)(local + 10);
}

// L06's workqueue entry deliberately traps. Register an independent raw K01
// upcall for this row, with the same pthread_t size.
static void upcall(u64 self, u64 port, u64 bottom) {
    volatile u64 word = 99;
    if (!port || (u64)&word < bottom || (u64)&word >= self) finish(81);
    store_rel(&gate, word);
    l06_ulock_wake(1, &gate);
    l06_sys(368, 4, 0, 0, 0, 0, 0, 0);
    finish(82);
}

void start(u64 input) {
    mode = input;
    if (mode == 3) {
        int err;
        l06_sys(SYS_BSDTHREAD_REGISTER, 0, (u64)upcall, sizeof(struct l06_thread), 0, 0, 0, &err);
        if (err || l06_sys(367, 0, 0, 0, 0, 0, 0, &err) || err) finish(83);
        if (l06_sys(368, 0x20, 0, 1, 0, 0, 0, &err) || err) finish(84);
        if (l06_ulock_wait(1, &gate, 0) || load_acq(&gate) != 99) finish(85);
        finish(37);
    }
    __pthread_init();
    if (mode == 1) l06_sys(999, 0, 0, 0, 0, 0, 0, 0);
    pthread_t main = pthread_self();
    for (int round = 0; round < 2; ++round) {
        store_rel(&gate, 0);
        for (u64 i = 0; i < 2; ++i) {
            addresses[i] = values[i] = 0;
            if (pthread_create(&threads[i], 0, worker, (void *)i)) finish(61+i);
        }
        for (u64 i = 0; i < 2; ++i) {
            void *result;
            if (pthread_join(threads[i], &result) || result != (void *)(51+i) ||
                values[i] != 41+i || pthread_self() != main) finish(63+i);
        }
    }
    finish(37);
}
