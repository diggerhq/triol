// C05 runs this dependency initializer before the protected executable.
extern unsigned long __stack_chk_guard;
extern long write(int, const void *, unsigned long);
static long (*volatile output)(int, const void *, unsigned long) = write;
static unsigned long first;

__attribute__((constructor)) static void before_main(void) {
    first = __stack_chk_guard;
    if (first) output(1, "READY\n", 6);
}

unsigned long initial_guard(void) { return first; }
