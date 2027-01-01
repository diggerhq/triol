/* Original probe: basic calls and their error results. Exits 37 only if every check held. */
#include <fcntl.h>
#include <stdlib.h>
#include "common.h"

int main(void) {
    int ok = 1;
    long p1 = getpid(), p2 = getpid();
    out(1, "self "); out_pid(1, p1); out(1, " again "); out_pid(1, p2); out(1, "\n");
    out(1, "parent "); out_pid(1, getppid()); out(1, "\n");
    if (p1 != p2 || p1 <= 0) ok = 0;

    errno = 0;
    long w = write(1, "payload\n", 8);
    out_err("write", w, errno);
    if (w != 8) ok = 0;

    errno = 0;
    w = write(1, "x", 0);
    out_err("write0", w, errno);
    if (w != 0) ok = 0;

    errno = 0;
    w = write(-1, "x", 1);
    out_err("writebad", w, errno);
    if (w != -1 || errno != EBADF) ok = 0;

    errno = 0;
    w = write(77, "x", 1);
    out_err("writeclosed", w, errno);
    if (w != -1 || errno != EBADF) ok = 0;

    errno = 0;
    w = open("missing-file", O_RDONLY);
    out_err("openmissing", w, errno);
    if (w != -1 || errno != ENOENT) ok = 0;

    errno = 0;
    w = close(77);
    out_err("closebad", w, errno);
    if (w != -1 || errno != EBADF) ok = 0;

    out(2, "stderr line\n");
    return ok ? 37 : 1;
}
