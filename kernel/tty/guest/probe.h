// Original K14-1 probes, Apache-2.0.
#ifdef REFERENCE
#include <signal.h>
#include <sys/wait.h>
#include <termios.h>
#include <unistd.h>
#else
// SDK-free Darwin arm64 ABI. See kernel/tty/vectors/facts.txt.
extern long write(int, const void *, unsigned long);
extern int getpid(void);
extern long bsd(long, long, long, long);
#define read(fd, p, n) bsd(fd, (long)(p), n, 3)
#define getpgrp() ((int)bsd(0, 0, 0, 81))
#define setpgid(p, g) bsd(p, g, 0, 82)
#define fork() bsd(0, 0, 0, 2)
#define waitpid(p, s, flags) bsd(p, (long)(s), flags, 7)
#define SIGINT 2
#define WTERMSIG(s) ((s) & 127)
#define WIFSIGNALED(s) (WTERMSIG(s) != 0 && WTERMSIG(s) != 127)
#define tcgetattr(fd, t) bsd(fd, 0x40487413, (long)(t), 54)
#define TCSAFLUSH 2
#define tcsetattr(fd, how, t) bsd(fd, 0x80487416, (long)(t), 54)
static inline int tcsetpgrp(int fd, int pg) {
    return bsd(fd, 0x80047476, (long)&pg, 54);
}
static inline int tcgetpgrp(int fd) {
    int pg;
    return bsd(fd, 0x40047477, (long)&pg, 54) ? -1 : pg;
}
struct termios {
    unsigned long input, output, control, local;
    unsigned char cc[20];
    unsigned long ispeed, ospeed;
};
_Static_assert(sizeof(struct termios) == 72, "Darwin LP64");
static inline void cfmakeraw(struct termios *t) {
    t->input = (t->input & ~0x27feUL) | 1;
    t->output &= ~1UL;
    t->control = (t->control & ~0x1300UL) | 0xb00;
    t->local &= ~0xa040059eUL;
    t->cc[16] = 1;
    t->cc[17] = 0;
}
#endif
#define say(s) (write(1, s, sizeof(s) - 1) == sizeof(s) - 1)
