#include "probe.h"
#include <spawn.h>
#include <string.h>
#include <sys/wait.h>
#ifdef __APPLE__
#include <libproc.h>
#include <sys/proc_info.h>
#endif

int main(int argc, char **argv) {
    if (argc == 2 && !strcmp(argv[1], "child")) {
        CHECK(write(1, "child", 5) == 5);
        char ack;
        CHECK(read(0, &ack, 1) == 1 && ack == '!');
        return 37;
    }
    int out[2], in[2];
    CHECK(pipe(out) == 0 && pipe(in) == 0);
    posix_spawn_file_actions_t actions;
    CHECK(posix_spawn_file_actions_init(&actions) == 0);
    CHECK(posix_spawn_file_actions_adddup2(&actions, in[0], 0) == 0);
    CHECK(posix_spawn_file_actions_adddup2(&actions, out[1], 1) == 0);
    for (int i = 0; i < 2; i++) {
        CHECK(posix_spawn_file_actions_addclose(&actions, in[i]) == 0);
        CHECK(posix_spawn_file_actions_addclose(&actions, out[i]) == 0);
    }
    pid_t child;
    char *args[] = {argv[0], "child", NULL};
    char *env[] = {NULL};
    CHECK(posix_spawn(&child, argv[0], &actions, NULL, args, env) == 0);
    CHECK(posix_spawn_file_actions_destroy(&actions) == 0);
    close(in[0]);
    close(out[1]);
    char data[5];
    CHECK(read(out[0], data, 5) == 5 && !memcmp(data, "child", 5));
#ifdef __APPLE__
    struct proc_bsdinfo info;
    CHECK(proc_pidinfo(child, PROC_PIDTBSDINFO, 0, &info, sizeof info) == sizeof info);
    CHECK(info.pbi_pid == (unsigned)child && info.pbi_ppid == (unsigned)getpid());
    puts("pid=child ppid=self");
#else
    puts("proc_pidinfo=unsupported");
#endif
    CHECK(write(in[1], "!", 1) == 1);
    int status;
    CHECK(waitpid(child, &status, 0) == child);
    CHECK(WIFEXITED(status) && WEXITSTATUS(status) == 37);
    puts("pipe=child exit=37");
}
