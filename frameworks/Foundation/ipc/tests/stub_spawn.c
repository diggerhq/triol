/* TEST STUB for K11 (kernel/spawn): tfi_spawn_ops on the host's posix_spawn.
 * glibc >= 2.34 for addclosefrom_np (POSIX_SPAWN_CLOEXEC_DEFAULT stand-in) and
 * >= 2.29 for addchdir_np. Not product code. Apache-2.0. */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "stub.h"

#include <errno.h>
#include <signal.h>
#include <spawn.h>
#include <sys/wait.h>

static int s_spawn(pid_t *pid, const char *path, char *const argv[], char *const envp[],
                   const char *cwd, const int child_fds[3]) {
    posix_spawn_file_actions_t fa;
    posix_spawn_file_actions_init(&fa);
    int e = 0;
    for (int i = 0; i < 3 && !e; i++)
        if (child_fds[i] >= 0) e = posix_spawn_file_actions_adddup2(&fa, child_fds[i], i);
    if (!e) e = posix_spawn_file_actions_addclosefrom_np(&fa, 3);
    if (!e && cwd) e = posix_spawn_file_actions_addchdir_np(&fa, cwd);
    posix_spawnattr_t at;
    posix_spawnattr_init(&at);
    /* Children start with default signal dispositions, as on Darwin with
     * POSIX_SPAWN_SETSIGDEF over all signals (the test ignores SIGPIPE). */
    sigset_t all;
    sigfillset(&all);
    posix_spawnattr_setsigdefault(&at, &all);
    sigset_t none;
    sigemptyset(&none);
    posix_spawnattr_setsigmask(&at, &none);
    posix_spawnattr_setflags(&at, POSIX_SPAWN_SETSIGDEF | POSIX_SPAWN_SETSIGMASK);
    if (!e) e = posix_spawn(pid, path, &fa, &at, argv, envp);
    posix_spawnattr_destroy(&at);
    posix_spawn_file_actions_destroy(&fa);
    return e;
}

static int s_wait(pid_t pid, int *status) {
    for (;;) {
        if (waitpid(pid, status, 0) == pid) return 0;
        if (errno != EINTR) return errno;
    }
}

static int s_kill(pid_t pid, int sig) { return kill(pid, sig) == 0 ? 0 : errno; }

static const tfi_spawn_ops ops = {s_spawn, s_wait, s_kill};
const tfi_spawn_ops *stub_spawn_ops(void) { return &ops; }
