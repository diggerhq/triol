extern unsigned long __stack_chk_guard;
extern void damage(volatile unsigned long *, unsigned long);
extern long write(int, const void *, unsigned long);
static long (*volatile output)(int, const void *, unsigned long) = write;
extern unsigned long initial_guard(void);

__attribute__((noinline)) static int protected_call(int corrupt) {
    volatile unsigned long buf[4];
    buf[0] = 37;
    if (corrupt) {
        damage(buf, initial_guard());
        output(1, "DAMAGED\n", 8);
    }
    return buf[0];
}

int main(int argc, char **argv) {
    unsigned long first = initial_guard();
    if (!first || first != __stack_chk_guard || argc != 2) return 2;
    int status = protected_call(argv[1][0] == 'x');
    output(1, "POST\n", 5);
    return status;
}
