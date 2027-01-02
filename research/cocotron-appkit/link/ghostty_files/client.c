// SPDX-License-Identifier: Apache-2.0
typedef struct { long sec, nsec; } Time;
typedef struct { unsigned long prefix[4]; Time access, modified; long rest[10]; } Stat;
extern int *__error(void);
extern int mkdir(const char *, unsigned short);
extern int open(const char *, int, ...);
extern int close(int);
extern int fstat(int, Stat *);
extern int stat(const char *, Stat *);
extern int renameat(int, const char *, int, const char *);
extern int renameatx_np(int, const char *, int, const char *, unsigned);
extern int futimens(int, const Time *);
extern int posix_spawn_file_actions_init(void **);
extern int posix_spawn_file_actions_addfchdir_np(void **, int);
extern int posix_spawn_file_actions_destroy(void **);
#define FAILS(call, code) ((call) == -1 && *__error() == (code))

int main(void) {
    if (mkdir("a", 0755) || mkdir("b", 0755)) return 40;
    int a = open("a", 0x100000), b = open("b", 0x100000);
    int fd = open("a/source", 0x202, 0600);
    int other = open("b/dest", 0x202, 0600);
    if (a < 0 || b < 0 || fd < 0 || other < 0) return 41;
    Stat s, t;
    if (fstat(fd, &s)) return 42;
    if (!FAILS(renameatx_np(a, "source", b, "dest", 4), 17)) return 43;
    if (stat("b/dest", &t) || s.prefix[1] == t.prefix[1]) return 44;
    if (!FAILS(renameatx_np(a, "source", b, "dest", 2), 45)) return 45;
    if (!FAILS(renameat(a, "source", b, (void *)1), 14)) return 46;
    if (!FAILS(renameat(999, "source", b, "dest"), 9)) return 47;
    if (renameat(a, "source", b, "dest")) return 48;
    if (!FAILS(stat("a/source", &t), 2) || stat("b/dest", &t) || t.prefix[1] != s.prefix[1]) return 49;
    if (renameatx_np(b, "dest", -2, "final", 4)) return 50;
    Time pair[] = {{-10, 12345}, {80, 987654321}};
    if (futimens(fd, pair) || stat("final", &t)) return 51;
    if (t.access.sec != -10 || t.access.nsec != 12345 ||
        t.modified.sec != 80 || t.modified.nsec != 987654321) return 52;
    pair[0].nsec = 1000000000;
    if (!FAILS(futimens(fd, pair), 22)) return 53;
    pair[0].nsec = -2;
    pair[1].nsec = -1;
    if (futimens(fd, pair) || fstat(fd, &t) || t.access.sec != -10 ||
        t.access.nsec != 12345 || t.modified.sec == 80) return 54;
    if (futimens(fd, 0) || fstat(fd, &t) || t.access.sec != t.modified.sec ||
        t.access.nsec != t.modified.nsec) return 55;
    if (close(fd) || !FAILS(futimens(fd, pair), 9)) return 56;
    void *actions = 0;
    if (posix_spawn_file_actions_init(&actions)) return 57;
    if (posix_spawn_file_actions_addfchdir_np(&actions, -1) != 9 ||
        posix_spawn_file_actions_addfchdir_np(&actions, b)) return 58;
    unsigned *words = actions;
    if (words[1] != 1 || words[2] != 6 || words[3] != (unsigned)b) return 59;
    if (posix_spawn_file_actions_destroy(&actions) || actions) return 60;
    if (close(a) || close(b) || close(other)) return 61;
    return 37;
}
