/* Call through a volatile pointer so a broken return remains observable. */
extern long c06_pid_seen(void);
static long (*volatile initialized)(void) = c06_pid_seen;
#if defined(REJECT)
static long rejected(long pid, long sig, long mode) {
    register long x0 asm("x0") = pid, x1 asm("x1") = sig, x2 asm("x2") = mode;
    register long nr asm("x16") = 37;
    asm volatile("svc #0x80\n\tcsel x0, x0, xzr, cs"
                 : "+r"(x0), "+r"(x1), "+r"(x2), "+r"(nr) : : "cc", "memory");
    return x0;
}
static void substitute(void) {
    long pid = initialized();
    if (rejected(pid + 1, 6, 1) != 3 || rejected(pid, 9, 1) != 22 ||
        rejected(pid, 6, 0) != 22) __builtin_trap();
}
#elif defined(EXIT134)
extern void _exit(int);
static void substitute(void) { _exit(134); }
#elif defined(TRAP)
static void substitute(void) { __builtin_trap(); }
#elif defined(RETURN)
static void substitute(void) {}
#else
extern void abort(void);
#define substitute abort
#endif
static void (*volatile terminate)(void) = substitute;

int main(void) {
    long pid = initialized();
    if (pid == 3) return 37;
    if (pid != 1 && pid != 2) return 95;
    terminate();
    return 96;
}
