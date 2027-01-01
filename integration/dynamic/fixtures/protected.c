/* C04-2 integration caller. The shared C06 kernel prepares both slide sets. */
extern unsigned long __stack_chk_guard;
extern void damage(volatile unsigned long *, unsigned long);
typedef struct opaque FILE;
extern FILE *__stdoutp, *__stderrp;
extern int fputs(const char *, FILE *), fprintf(FILE *, const char *, ...), fflush(FILE *);
extern long c06_pid_seen(void);
typedef unsigned __int128 u128;
static volatile u128 dividend = (u128)-2, divisor = 3;
static long (*volatile initialized)(void) = c06_pid_seen;

__attribute__((noinline)) static int protected_call(void) {
    volatile unsigned long buf[4];
    buf[0] = 37;
    u128 a = dividend, b = divisor;
    u128 expected = ((u128)0x5555555555555555ULL << 64) | 0x5555555555555554ULL;
    if (a / b != expected || a % b != 2) return 94;
    if (!__stack_chk_guard || initialized() <= 0) return 91;
    if (fputs("READY", __stdoutp) < 0 || fflush(__stdoutp)) return 92;
    if (fprintf(__stderrp, "%s", "ERR") != 3 || fflush(__stderrp)) return 93;
#ifdef CORRUPT
    damage(buf, __stack_chk_guard);
    fputs("DAMAGED", __stdoutp);
#endif
    return buf[0];
}

int main(void) {
    int status = protected_call();
    fputs("POST", __stdoutp);
    return status;
}
