#include "probe.h"

int main(void) {
#ifdef REFERENCE
    if (signal(SIGTTOU, SIG_IGN) == SIG_ERR ||
        signal(SIGINT, SIG_DFL) == SIG_ERR) return 20;
#endif
    int shell = getpgrp();
    if (shell != tcgetpgrp(0)) return 21;
    int child = fork();
    if (child < 0) return 22;
    if (!child) {
        // The parent makes us foreground before we prompt for input.
        while (tcgetpgrp(0) == shell) {}
        if (tcgetpgrp(0) != getpid() || !say("foreground\n")) return 23;
        char c;
        (void)read(0, &c, 1);
        return 24; // SIGINT must terminate this process
    }
    if (setpgid(child, child) || tcsetpgrp(0, child)) return 25;
    int status;
    if (waitpid(child, &status, 0) != child || !WIFSIGNALED(status) ||
        WTERMSIG(status) != SIGINT) return 26;
    if (tcsetpgrp(0, shell) || tcgetpgrp(0) != shell) return 27;
    return say("shell survived, child SIGINT\n") ? 0 : 28;
}
