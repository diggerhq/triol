/* Original probe: fork, wait and report PIDs by relationship. The child writes first. */
#include <sys/wait.h>
#include "common.h"

int main(void) {
    long self = getpid();
    pid_t c = fork();
    if (c < 0) { out_err("fork", -1, errno); return 2; }
    if (c == 0) {
        out(1, "child "); out_pid(1, getpid()); out(1, " parent "); out_pid(1, getppid()); out(1, "\n");
        _exit(5);
    }
    int st = 0;
    pid_t r = waitpid(c, &st, 0);
    out(1, "parent "); out_pid(1, self); out(1, " reaped "); out_pid(1, r);
    out(1, " exited "); out_num(1, WIFEXITED(st) ? WEXITSTATUS(st) : -1); out(1, "\n");
    errno = 0;
    long again = waitpid(-1, &st, 0);
    out_err("waitnone", again, errno);
    return (r == c && WIFEXITED(st) && again == -1 && errno == ECHILD) ? 0 : 1;
}
