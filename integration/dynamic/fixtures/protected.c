/* C04-2 integration caller. The shared C06 kernel prepares both slide sets. */
extern unsigned long __stack_chk_guard;
extern void damage(volatile unsigned long *, unsigned long);
extern long write(int, const void *, unsigned long);
extern long c06_pid_seen(void);
static long (*volatile output)(int, const void *, unsigned long) = write;
static long (*volatile initialized)(void) = c06_pid_seen;

__attribute__((noinline)) static int protected_call(void) {
    volatile unsigned long buf[4];
    buf[0] = 37;
    if (!__stack_chk_guard || initialized() <= 0) return 91;
    output(1, "READY", 5);
#ifdef CORRUPT
    damage(buf, __stack_chk_guard);
    output(1, "DAMAGED", 7);
#endif
    return buf[0];
}

int main(void) {
    int status = protected_call();
    output(1, "POST", 4);
    return status;
}
