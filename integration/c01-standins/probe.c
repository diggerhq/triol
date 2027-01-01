extern void *__stdoutp, *__stderrp;
extern int printf(const char *, ...), fprintf(void *, const char *, ...);
extern int fputs(const char *, void *), putchar(int), fflush(void *);
extern unsigned long fwrite(const void *, unsigned long, unsigned long, void *);
extern long c06_pid_seen(void);
int main(void) {
    if (c06_pid_seen() == 3) return 37;
    if (printf("%s %d %u %x %c %%\n", "ok", -2147483647-1, ~0u, 0xabcdu, 'Z')
        != sizeof("ok -2147483648 4294967295 abcd Z %\n") - 1) return 1;
    if (putchar(0x141) != 'A' || fputs("B", __stdoutp) < 0) return 2;
    if (fwrite("C\0DE", 2, 2, __stdoutp) != 2) return 3;
    if (fprintf(__stderrp, "%d", 0) != 1 || fflush(0) || fflush(__stdoutp)) return 4;
    if (printf("%lu", 1ul) >= 0 || fwrite("x", 2, ~0ul, __stdoutp)) return 5;
    return 0;
}
