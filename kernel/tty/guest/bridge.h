// Included into a temporary C05 harness. Same single-vCPU trap ABI.
// Never give Rust a user pointer. Validate each user page before copying.
extern int console(int, u32, u32, u8 *, u64);
void fatal(void) { die("K14 bridge"); }
void uart_write(u8 byte) { putc_(byte); }
u8 uart_read(void) {
    while (*(volatile u32 *)(UART + 0x18) & 16) {}
    return *(volatile u32 *)UART;
}

static void copyout(u64 va, const u8 *src, u64 len) {
    if (!user_readable(va, len)) die("bad user buffer");
    for (u64 p = va & ~0x3ffful; p < va + len; p += 0x4000) {
        __asm__ volatile("at s1e0w, %0; isb" ::"r"(p));
        if (SYSREG_R(PAR_EL1) & 1) die("read-only buffer");
    }
    for (u64 i = 0; i < len; i++) ((u8 *)va)[i] = src[i];
}

// One cooperative fork. Swap writable pages, trap registers and B08 state
// at wait4 and again on child death. Read-only pages stay shared.
static u64 other[34], pages[128][2048];
static struct tirol_fp_state other_fp;
static int current = 10, forked;

static void exchange(u64 *f, int save_only) {
    const u64 *d = (const u64 *)DESC_PA;
    u64 n = 0;
    for (u64 i = 0; i < d[5]; i++) {
        if (d[18 + 3*i] != 3) continue;
        if (n == 128) die("fork page limit");
        u64 *p = (u64 *)d[17 + 3*i];
        for (int j = 0; j < 2048; j++) {
            u64 v = p[j];
            if (!save_only) p[j] = pages[n][j];
            pages[n][j] = v;
        }
        n++;
    }
    for (int i = 0; i < 34; i++) {
        u64 v = f[i];
        if (!save_only) f[i] = other[i];
        other[i] = v;
    }
    struct tirol_fp_state tmp = task_fp;
    if (!save_only) task_fp = other_fp;
    other_fp = tmp;
}

static void dispatch(u64 *f) {
    u64 nr = f[16], addr = f[1], len = f[2];
    u8 data[128] = {0};
    if (nr == 20) { f[0] = current; return; }
    if (nr == 81) { f[0] = console(current, 81, 0, data, 0); return; }
    if (nr == 2 && !forked) {
        forked = 1;
        console(current, 2, 0, data, 0);
        exchange(f, 1);
        other[0] = current;
        other[1] = 1;
        f[0] = 20;
        f[1] = 0;
        return;
    }
    if (nr == 82 && f[0] == 20 && f[1] == 20) {
        f[0] = console(current, 82, f[1], data, 0);
        return;
    }
    if (nr == 7 && forked && current == 10 && f[0] == 20 && !f[2]) {
        current = 20;
        exchange(f, 0);
        return;
    }
    if (nr == 54) {
        addr = f[2];
        len = (f[1] >> 16) & 0x1fff;
    } else if (nr != 3 && nr != 4) die("unsupported call");
    if (f[0] != (nr == 4) || len > sizeof data || !user_readable(addr, len))
        die("bad tty call");
    if (nr == 4 || (nr == 54 && (f[1] & 0x80000000)))
        for (u64 i = 0; i < len; i++) data[i] = ((u8 *)addr)[i];
    int rc = console(current, nr, f[1], data, len);
    if (rc == -10) die("SIGINT shell");
    if (rc == -20 && current == 20) {
        current = 10;
        exchange(f, 0);
        const u8 status[4] = {2, 0, 0, 0};
        copyout(f[1], status, sizeof status);
        f[0] = 20;
        return;
    }
    if (rc < 0 || (u64)rc > len) die("bad result");
    if (nr == 3) copyout(addr, data, rc);
    if (nr == 54 && (f[1] & 0x40000000)) copyout(addr, data, len);
    f[0] = rc;
}
