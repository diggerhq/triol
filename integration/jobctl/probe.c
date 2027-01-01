/* SPDX-License-Identifier: Apache-2.0
 * Original arm64 Darwin probes. Only run as isolated children of the test harness. */
#ifdef REFERENCE
#include <signal.h>
#include <sys/wait.h>
#include <unistd.h>
#else
extern int getpid(void);
static int (*volatile pid_call)(void) = getpid;
#define getpid pid_call
#define SIGTSTP 18
#define SIGCONT 19
#define SIGTTIN 21
#define WUNTRACED 2
#define WCONTINUED 16
#define WIFSTOPPED(s) (((s) & 255) == 127 && WSTOPSIG(s) != SIGCONT)
#define WSTOPSIG(s) (((s) >> 8) & 255)
#define WIFCONTINUED(s) ((s) == ((SIGCONT << 8) | 127))

/* Carry distinguishes errno. Keep the second return for pipe and fork.
 * Single-threaded, one address space per child. */
static long second;
static long call(long nr, long a, long b, long c, long d, long e) {
    register long x16 __asm__("x16") = nr;
    register long x0 __asm__("x0") = a;
    register long x1 __asm__("x1") = b;
    register long x2 __asm__("x2") = c;
    register long x3 __asm__("x3") = d;
    register long x4 __asm__("x4") = e;
    long error;
    __asm__ volatile("svc #0x80\n cset %0, cs"
        : "=r"(error), "+r"(x0), "+r"(x1)
        : "r"(x16), "r"(x2), "r"(x3), "r"(x4) : "memory", "cc");
    second = x1;
    return error ? -x0 : x0;
}
#define SYS(n,a,b,c) call(n,(long)(a),(long)(b),(long)(c),0,0)
#define read(f,p,n) SYS(3,f,p,n)
#define write(f,p,n) SYS(4,f,p,n)
#define close(f) SYS(5,f,0,0)
#define dup2(f,t) SYS(90,f,t,0)
#define waitpid(p,s,o) SYS(7,p,s,o)
#define setpgid(p,g) SYS(82,p,g,0)
#define kill(p,s) SYS(37,p,s,1)
static int tcsetpgrp(int fd, int group) { return SYS(54,fd,0x80047476,&group); }
static int tcgetpgrp(int fd) {
    int group = -1;
    int r = SYS(54,fd,0x40047477,&group);
    return r < 0 ? r : group;
}
static int pipe(int *fd) {
    int r = SYS(42,0,0,0);
    if (r < 0) return r;
    fd[0] = r;
    fd[1] = second;
    return 0;
}
static int fork(void) {
    int r = SYS(2,0,0,0);
    return r < 0 || !second ? r : 0;
}
#endif

/* Process 1 writes one byte and exits 3. Stage 2 must see EOF and exit 7. */
static int pipeline(void) {
    int fd[2], s, t;
    char ch;
    int r = pipe(fd);
    if (r < 0) return r;
    int a = fork();
    if (a < 0) return a;
    if (!a) {
        close(fd[0]);
        if (dup2(fd[1],1) != 1) return 41;
        close(fd[1]);
        return write(1,"x",1) == 1 ? 3 : 42;
    }
    int b = fork();
    if (b < 0) return b;
    if (!b) {
        close(fd[1]);
        if (dup2(fd[0],0) != 0) return 43;
        close(fd[0]);
        return read(0,&ch,1) == 1 && ch == 'x' && read(0,&ch,1) == 0 ? 7 : 44;
    }
    close(fd[0]);
    close(fd[1]);
    return waitpid(a,&s,0) == a && s == (3 << 8) &&
           waitpid(b,&t,0) == b && t == (7 << 8) ? 0 : 45;
}

/* PTY driver sends ^Z after READY. Block the child on a pipe across fg
 * so the continued event cannot race its exit. */
static int job(int background) {
    int fd[2], s;
    char ch;
    int r = pipe(fd);
    if (r < 0) return r;
    int p = fork();
    if (p < 0) return p;
    if (!p) {
        if (setpgid(0,0)) return 51;
        close(fd[1]);
        if (background) return read(0,&ch,1) == 1 && ch == 'x' ? 0 : 52;
        return read(fd[0],&ch,1) == 1 ? 0 : 53;
    }
    close(fd[0]);
#ifndef REFERENCE
    /* Only the shell should be able to reclaim the tty from the background. */
    unsigned mask = 1u << (22 - 1);
    if (SYS(48,1,&mask,0)) return 66;
#endif
    if (setpgid(p,p)) return 54;
    if (!background) {
        if (tcsetpgrp(0,p) || tcgetpgrp(0) != p) return 55;
        if (write(1,"READY\n",6) != 6) return 56;
    }
    if (waitpid(p,&s,WUNTRACED) != p || !WIFSTOPPED(s) ||
        WSTOPSIG(s) != (background ? SIGTTIN : SIGTSTP)) return 57;
    if (tcsetpgrp(0,getpid()) || tcsetpgrp(0,p) || kill(-p,SIGCONT)) return 58;
    if (waitpid(p,&s,WCONTINUED) != p || !WIFCONTINUED(s)) return 59;
    if (background) {
        if (write(1,"INPUT\n",6) != 6) return 60;
    } else if (write(fd[1],"x",1) != 1) return 61;
    return waitpid(p,&s,0) == p && !s && !tcsetpgrp(0,getpid()) ? 0 : 62;
}

#ifndef REFERENCE
static int probe(char key) {
    int s = 0, fd[2], pid = getpid();
    char *args[] = {"/bin/probe", "0", 0};
    char *env[] = {0};
    int r;
    switch (key) {
    case '0': return pid > 0 ? 0 : 40;
    case 'a': r = SYS(147,0,0,0); return r == pid ? 0 : r < 0 ? r : 41;
    case 'b': return setpgid(0,0);
    case 'c': r = SYS(81,0,0,0); return r > 0 ? 0 : r ? r : 42;
    case 'd': return tcsetpgrp(0,pid);
    case 'e': r = tcgetpgrp(0); return r > 0 ? 0 : r ? r : 43;
    case 'f': return SYS(54,0,0x80047476,&pid);
    case 'g': return kill(-20,20);
    case 'h': return kill(-20,18);
    case 'i': return kill(-20,21);
    case 'j': return kill(-20,22);
    case 'k': return kill(-20,19);
    case 'l': return kill(-20,2);
    case 'm': return waitpid(-1,&s,WUNTRACED|1);
    case 'n': return waitpid(-1,&s,WCONTINUED|1);
    case 'o': return SYS(7,-1,&s,WUNTRACED|1);
    case 'p': return SYS(7,-1,&s,WCONTINUED|1);
    case 'q': return SYS(111,0,0,0);
    case 'r': r = pipe(fd); return r ? r : fd[0] == fd[1] ? 44 : 0;
    case 's': r = dup2(1,9); return r == 9 ? 0 : r < 0 ? r : 45;
    case 't': r = SYS(92,1,2,1); return r ? r : SYS(92,1,1,0) == 1 ? 0 : 46;
    case 'u': return call(244,(long)&s,(long)args[0],0,(long)args,(long)env);
    case 'v': r = fork(); return r <= 0 ? r : waitpid(r,&s,0) == r && !s ? 0 : 47;
    case 'w': return SYS(59,args[0],args,env);
    default: return 64;
    }
}
#endif

int main(int argc, char **argv) {
    if (argc != 2) return 64;
    char key = argv[1][0];
    if (key == 'P') return pipeline();
    if (key == 'Z' || key == 'B') {
#ifdef REFERENCE
        if (signal(SIGTTOU,SIG_IGN) == SIG_ERR) return 65;
#endif
        return job(key == 'B');
    }
#ifdef REFERENCE
    return 64;
#else
    return probe(key);
#endif
}
