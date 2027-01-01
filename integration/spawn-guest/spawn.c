// SPDX-License-Identifier: Apache-2.0
// Darwin arm64 public C interfaces. Use bound pointers like C06, without lazy stubs.
typedef unsigned sigset;
typedef void (*handler)(int);
typedef void *actions;
typedef void *attrs;
#define API(ret, name, ...) \
    extern ret name(__VA_ARGS__); \
    static ret (*volatile const p_##name)(__VA_ARGS__) = name
API(int, posix_spawn, int *, const char *, const actions *, const attrs *, char **, char **);
API(int, posix_spawn_file_actions_init, actions *);
API(int, posix_spawn_file_actions_addopen, actions *, int, const char *, int, unsigned short);
API(int, posix_spawn_file_actions_adddup2, actions *, int, int);
API(int, posix_spawn_file_actions_addclose, actions *, int);
API(int, posix_spawn_file_actions_destroy, actions *);
API(int, posix_spawnattr_init, attrs *);
API(int, posix_spawnattr_setflags, attrs *, short);
API(int, posix_spawnattr_setpgroup, attrs *, int);
API(int, posix_spawnattr_setsigmask, attrs *, const sigset *);
API(int, posix_spawnattr_setsigdefault, attrs *, const sigset *);
API(int, posix_spawnattr_destroy, attrs *);
API(int, waitpid, int, int *, int);
API(int, getpid, void);
API(int, getpgrp, void);
API(int, sigprocmask, int, const sigset *, sigset *);
API(handler, signal, int, handler);
API(int, close, int);
API(int *, __error, void);
API(long, read, int, void *, unsigned long);
API(long, write, int, const void *, unsigned long);

enum { USR1 = 30, USR2 = 31, SETMASK = 3, EBADF = 9 };
enum { SETPGROUP = 2, SETSIGDEF = 4, SETSIGMASK = 8, UNKNOWN = 16 };
static const sigset mask = 1u << (USR1 - 1), defaults = 1u << (USR2 - 1);

static int closed(int fd) {
    return p_close(fd) == -1 && *p___error() == EBADF;
}

static int child(char mode) {
    if (mode == 'f') {
        unsigned magic;
        if (!closed(9)) return 41;
        if (p_read(8, &magic, sizeof magic) != sizeof magic || magic != 0xfeedfacf) return 42;
        return p_close(8) ? 43 : 0;
    }
    if (mode != 'a' && mode != 'i') return 44;
    sigset seen;
    if (p_sigprocmask(SETMASK, 0, &seen)) return 45;
    handler old = p_signal(USR2, (handler)0);
    if (mode == 'i') return seen == defaults && old == (handler)1 ? 0 : 46;
    if (p_getpgrp() != p_getpid()) return 47;
    if (seen != mask) return 48;
    return old == (handler)0 ? 0 : 49;
}

static int run(char *path, char *mode, actions *fa, attrs *attr) {
    char *args[] = {path, "child", mode, 0}, *env[] = {0};
    int pid = -1, status = -1;
    int error = p_posix_spawn(&pid, path, fa, attr, args, env);
    if (error) return *mode == 'e' && error == EBADF ? 0 : 51;
    if (pid <= 0 || p_waitpid(pid, &status, 0) != pid) return 52;
    if (*mode == 'e') return 53;
    if (status & 255) return 54;
    return (status >> 8) & 255;
}

#define CHECK(expr) do { int result = (expr); if (result) return result; } while (0)
int main(int argc, char **argv) {
    if (argc == 3 && argv[1][0] == 'c') return child(argv[2][0]);
    if (argc < 1 || argc > 2) return 60;
    char *path = argv[0];
    actions fa;
    // Ensure the source is closed even if the launcher inherited descriptors.
    p_close(9);
    p_close(8);
    CHECK(p_posix_spawn_file_actions_init(&fa));
    CHECK(p_posix_spawn_file_actions_addopen(&fa, 9, path, 0, 0));
    CHECK(p_posix_spawn_file_actions_adddup2(&fa, 9, 8));
    CHECK(p_posix_spawn_file_actions_addclose(&fa, 9));
    CHECK(run(path, "f", &fa, 0));
    CHECK(p_posix_spawn_file_actions_destroy(&fa));
    if (!closed(8) || !closed(9)) return 61;
    CHECK(p_posix_spawn_file_actions_init(&fa));
    CHECK(p_posix_spawn_file_actions_adddup2(&fa, 9, 8));
    CHECK(run(path, "e", &fa, 0));
    CHECK(p_posix_spawn_file_actions_destroy(&fa));

    // First prove that exec inherits the ignored disposition and old mask.
    if (p_signal(USR2, (handler)1) == (handler)-1) return 62;
    CHECK(p_sigprocmask(SETMASK, &defaults, 0));
    CHECK(run(path, "i", 0, 0));
    attrs attr;
    CHECK(p_posix_spawnattr_init(&attr));
    CHECK(p_posix_spawnattr_setpgroup(&attr, 0));
    CHECK(p_posix_spawnattr_setsigmask(&attr, &mask));
    CHECK(p_posix_spawnattr_setsigdefault(&attr, &defaults));
    CHECK(p_posix_spawnattr_setflags(&attr, SETPGROUP | SETSIGMASK | SETSIGDEF));
    CHECK(run(path, "a", 0, &attr));
    CHECK(p_posix_spawnattr_setflags(&attr, SETPGROUP | SETSIGMASK | SETSIGDEF | UNKNOWN));
    CHECK(run(path, "a", 0, &attr));
    CHECK(p_posix_spawnattr_destroy(&attr));
    static const char ok[] = "open_dup_close ok\nclosed_dup EBADF\ninherit ok\nattributes ok\nunknown_flag ok\n";
    return p_write(1, ok, sizeof ok - 1) == sizeof ok - 1 ? 0 : 63;
}
