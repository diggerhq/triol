// Test-only PL011 sender for QEMU virt. No kernel, EL0, or Swift.
static void put(char c) {
    volatile unsigned *uart = (volatile unsigned *)0x09000000;
    while (uart[6] & (1u << 5)) {}
    uart[0] = c;
}

static void text(const char *s) {
    while (*s) put(*s++);
}

static void hex(unsigned char b) {
    const char *digits = "0123456789abcdef";
    put(digits[b >> 4]);
    put(digits[b & 15]);
}

static void line(const char *s) {
    text("T0 DATA 1 1 ");
    while (*s) hex(*s++);
    hex('\n');
    put('\n');
}

void send_records(void) {
    volatile unsigned char *input = (volatile unsigned char *)0x41000000;
    text("T0 BOOT 14\nT0 START 1\nT0 DATA 1 1 ");
    for (int i = 0; i < 16; ++i) hex(input[i]);
    put('\n');
    line("start");
#ifdef EARLY
    line("done");
    line("child");
#else
    line("child");
    line("done");
#endif
#ifdef BAD_EXIT
    text("T0 EXIT 1 1\nT0 CLEAN 0 0\nT0 END\n");
#else
    text("T0 EXIT 1 0\nT0 CLEAN 0 0\nT0 END\n");
#endif
    for (;;) __asm__ volatile("wfe");
}

__asm__(".global _start\n_start:\nmov x0, #0x40800000\nmov sp, x0\nb send_records");
