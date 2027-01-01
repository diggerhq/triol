/* Original probe: copy stdin to stdout with a byte count, and print argv and the environment. */
#include "common.h"
extern char **environ;

int main(int argc, char **argv) {
    out(1, "argc "); out_num(1, argc); out(1, "\n");
    for (int i = 1; i < argc; i++) { out(1, "arg "); out(1, argv[i]); out(1, "\n"); }
    for (char **e = environ; *e; e++) { out(1, "env "); out(1, *e); out(1, "\n"); }
    char buf[256];
    long total = 0;
    for (;;) {
        ssize_t r = read(0, buf, sizeof buf);
        if (r < 0) { out_err("read", r, errno); return 2; }
        if (r == 0) break;
        ssize_t off = 0;
        while (off < r) {
            ssize_t w = write(1, buf + off, (size_t)(r - off));
            if (w <= 0) return 3;
            off += w;
        }
        total += r;
    }
    out(1, "\nstdin bytes "); out_num(1, total); out(1, "\n");
    return 0;
}
