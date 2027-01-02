// Original Apache-2.0 arm64 Darwin probe. Wire offsets from K03 v0.
// Raw traps for K03's thin libSystem. Each write is one K03 observation.
typedef unsigned long U;
typedef unsigned int W;
typedef void (*Handler)(int, void *, void *);
extern long trap(U, U, U, U, U, U, U, long);
extern void trampoline(void);
extern int getpid(void);

static long bsd(long n, U a, U b, U c) {
    return trap(a, b, c, 0, 0, 0, 0, n);
}

static void emit(W tag, W a, U b, U c, U d) {
    struct { W tag, a; U b, c, d; } record = {tag, a, b, c, d};
    if (bsd(4, 1, (U)&record, sizeof record) != 32) __builtin_trap();
}

static void segv(int sig, void *info, void *context) {
    char *si = info;
    if (*(int *)si != sig) __builtin_trap();
    U *mc = *(U **)((char *)context + 48);
    emit(3, sig, *(int *)(si + 8), *(U *)(si + 24), 0);
    mc[272 / 8] += 4; // resume after the single A64 load
}

static void alarm_handler(int sig, void *info, void *context) {
    (void)context;
    if (*(int *)info != sig) __builtin_trap();
    emit(6, sig, *(int *)((char *)info + 8), 0, 0);
}

static long install(int sig, Handler handler) {
    struct { Handler fn; void (*tramp)(void); W mask, flags; }
        act = {handler, trampoline, 0, 0x40}; // SA_SIGINFO
    return bsd(46, sig, (U)&act, 0);
}

enum { port = 0x503, reply_port = 0x603 }; // K03 harness receive rights
static long message(W *buf, W options, W send, W receive, W name) {
    return trap((U)buf, options, send, receive, name, 0, 0, -31);
}

// Second EL0 thread. Decline EXC_BAD_ACCESS so BSD must handle the fault.
void server(void) {
    W all = ~0u, msg[64];
    if (bsd(48, 3, (U)&all, 0) || message(msg, 2, 0, sizeof msg, port))
        __builtin_trap();
    if (msg[1] != 84 || msg[16] != 2) __builtin_trap();
    U code = msg[17] | ((U)msg[18] << 32);
    U address = msg[19] | ((U)msg[20] << 32);
    emit(2, msg[15], code, address, msg[5]);
    W reply[] = {0x12, 36, msg[2], 0, 0, msg[5]+100, 0, 1, 5};
    if (message(reply, 1, sizeof reply, 0, 0)) __builtin_trap();
    message(msg, 2, 0, sizeof msg, port);
    __builtin_trap(); // no further exception expected
}

int main(void) {
    if (getpid() <= 0 || install(11, segv) || install(14, alarm_handler)) return 10;
    // task_set_exception_ports, mask BAD_ACCESS, DEFAULT | MACH_EXCEPTION_CODES
    W task = bsd(-28, 0, 0, 0);
    W set[] = {0x80001513, 60, task, reply_port, 0, 3413, 1, port, 0,
               20u << 16, 0, 1, 2, 0x80000001, 5};
    if (message(set, 3, sizeof set, 36, reply_port) || set[8]) return 20;
    __asm__ volatile("ldr xzr, [%0]" :: "r"(0xdead0000UL) : "memory");

    W block = 1u << 13;
    U timer[] = {0, 0, 0, 50000};
    if (bsd(48, 1, (U)&block, 0) || bsd(83, 0, (U)timer, 0)) return 30;
    return bsd(111, 0, 0, 0) == -4 ? 0 : 40; // EINTR
}
