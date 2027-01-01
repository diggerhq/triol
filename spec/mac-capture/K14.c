#include "probe.h"
#include <signal.h>
#include <string.h>
#include <sys/wait.h>
#include <termios.h>
#ifdef __APPLE__
#include <util.h>
#else
#include <pty.h>
#endif

int main(void) {
    int master, sync[2];
    CHECK(pipe(sync) == 0);
    pid_t child = forkpty(&master, NULL, NULL, NULL);
    CHECK(child >= 0);
    if (!child) {
        close(sync[0]);
        CHECK(tcgetpgrp(0) == getpgrp());
        struct termios saved, raw, restored;
        CHECK(tcgetattr(0, &saved) == 0);
        CHECK((saved.c_lflag & ISIG) && saved.c_cc[VINTR] == 3);
        raw = saved;
        cfmakeraw(&raw);
        CHECK(tcsetattr(0, TCSANOW, &raw) == 0);
        CHECK(write(sync[1], "r", 1) == 1);
        char key;
        CHECK(read(0, &key, 1) == 1 && key == 'a');
        CHECK(read(0, &key, 1) == 1 && key == 3);
        CHECK(tcsetattr(0, TCSANOW, &saved) == 0);
        CHECK(tcgetattr(0, &restored) == 0);
        CHECK(restored.c_lflag == saved.c_lflag && restored.c_iflag == saved.c_iflag &&
              restored.c_oflag == saved.c_oflag && restored.c_cflag == saved.c_cflag &&
              !memcmp(restored.c_cc, saved.c_cc, NCCS));
        CHECK(signal(SIGINT, SIG_DFL) != SIG_ERR);
        CHECK(write(sync[1], "s", 1) == 1);
        pause();
        _exit(1);
    }
    close(sync[1]);
    char stage;
    CHECK(read(sync[0], &stage, 1) == 1 && stage == 'r');
    CHECK(write(master, "a\003", 2) == 2);
    CHECK(read(sync[0], &stage, 1) == 1 && stage == 's');
    CHECK(write(master, "\003", 1) == 1);
    int status;
    CHECK(waitpid(child, &status, 0) == child);
    CHECK(WIFSIGNALED(status) && WTERMSIG(status) == SIGINT);
    puts("raw=61,03 restored=1 foreground=SIGINT");
}
