/* A10 original probe (written for Tirol ticket A10). A thin macOS CLI that touches only libSystem calls:
 * write, getpid, errno. Prints one line and exits 37 only when getpid is stable, write(1) returns the full
 * length and write(-1) fails with EBADF (9). Any other outcome exits 1..3, so a runtime that fakes a call
 * cannot produce 37. No SDK headers are needed: prototypes are declared here. */
long write(int fd, const void *buf, unsigned long n);
int getpid(void);
int *__error(void);

static unsigned long len(const char *s) { unsigned long n = 0; while (s[n]) n++; return n; }

int main(int argc, char **argv) {
    int p1 = getpid(), p2 = getpid();
    const char *msg = "A10 PROBE OK\n";
    long w = write(1, msg, len(msg));
    long bad = write(-1, msg, 1);
    int e = *__error();
    if (p1 <= 0 || p1 != p2) return 1;
    if (w != (long)len(msg)) return 2;
    if (bad != -1 || e != 9) return 3;
    return 37;
}
