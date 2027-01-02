/* Host implementation of Ports.h (test configuration only). Unix sockets in
 * $TIROL_AX_DIR stand in for the guest's app endpoints and the X04/window
 * server event route. Trust stands in for the guest setting store: file
 * $TIROL_AX_DIR/trusted lists one app identity per line, absent = off. The
 * identity is the basename of /proc/<pid>/exe, taken from the kernel; the
 * guest will use the loader's app identity instead. */
#define _GNU_SOURCE
#include "Ports.h"
#include "hostports.h"
#include <errno.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

static const char *dir(void)
{
    const char *d = getenv("TIROL_AX_DIR");
    if (!d) {
        fprintf(stderr, "TIROL_AX_DIR unset\n");
        exit(2);
    }
    return d;
}

int HostIdentity(int pid, char *out, size_t max)
{
    char link[64], path[512];
    snprintf(link, sizeof link, "/proc/%d/exe", pid);
    ssize_t n = readlink(link, path, sizeof path - 1);
    if (n <= 0)
        return 0;
    path[n] = 0;
    const char *base = strrchr(path, '/');
    snprintf(out, max, "%s", base ? base + 1 : path);
    return 1;
}

int HostTrusted(int pid)
{
    char id[256], line[256], path[512];
    if (!HostIdentity(pid, id, sizeof id))
        return 0;
    snprintf(path, sizeof path, "%s/trusted", dir());
    FILE *f = fopen(path, "r");
    if (!f)
        return 0;
    int ok = 0;
    while (!ok && fgets(line, sizeof line, f)) {
        line[strcspn(line, "\n")] = 0;
        ok = strcmp(line, id) == 0;
    }
    fclose(f);
    return ok;
}

static int addr(struct sockaddr_un *a, const char *name)
{
    memset(a, 0, sizeof *a);
    a->sun_family = AF_UNIX;
    int n = snprintf(a->sun_path, sizeof a->sun_path, "%s/%s", dir(), name);
    return n > 0 && (size_t)n < sizeof a->sun_path;
}

int HostListen(const char *name)
{
    struct sockaddr_un a;
    int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
    if (fd < 0 || !addr(&a, name))
        return -1;
    unlink(a.sun_path);
    if (bind(fd, (struct sockaddr *)&a, sizeof a) || listen(fd, 8)) {
        close(fd);
        return -1;
    }
    return fd;
}

int HostConnect(const char *name)
{
    struct sockaddr_un a;
    int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
    if (fd < 0 || !addr(&a, name))
        return -1;
    if (connect(fd, (struct sockaddr *)&a, sizeof a)) {
        close(fd);
        return -1;
    }
    return fd;
}

int HostAccept(int fd, int *peer)
{
    int c = accept4(fd, 0, 0, SOCK_CLOEXEC);
    struct ucred cred;
    socklen_t len = sizeof cred;
    if (c < 0)
        return -1;
    if (getsockopt(c, SOL_SOCKET, SO_PEERCRED, &cred, &len)) {
        close(c);
        return -1;
    }
    *peer = cred.pid;
    return c;
}

int HIPortSelfPid(void) { return getpid(); }
int HIPortTrusted(int pid) { return HostTrusted(pid); }

int HIPortListenApp(void)
{
    char name[32];
    snprintf(name, sizeof name, "ax.%d", getpid());
    return HostListen(name);
}

int HIPortAccept(int l, int *peer) { return HostAccept(l, peer); }

int HIPortConnectApp(int pid)
{
    char name[32];
    snprintf(name, sizeof name, "ax.%d", pid);
    return HostConnect(name);
}

int HIPortConnectEvents(void) { return HostConnect("events"); }

long HIPortWrite(int h, const void *b, unsigned long n)
{
    unsigned long done = 0;
    while (done < n) {
        ssize_t w = send(h, (const char *)b + done, n - done, MSG_NOSIGNAL);
        if (w < 0 && errno == EINTR)
            continue;
        if (w <= 0)
            return -1;
        done += (unsigned long)w;
    }
    return (long)done;
}

long HIPortRead(int h, void *b, unsigned long n)
{
    ssize_t r;
    do
        r = read(h, b, n);
    while (r < 0 && errno == EINTR);
    return r;
}

int HIPortWait(const int *h, int n, int timeoutMs)
{
    struct pollfd p[32];
    if (n > 32)
        n = 32;
    for (int i = 0; i < n; i++) {
        p[i].fd = h[i];
        p[i].events = POLLIN;
        p[i].revents = 0;
    }
    int r;
    do
        r = poll(p, (nfds_t)n, timeoutMs);
    while (r < 0 && errno == EINTR);
    for (int i = 0; r > 0 && i < n; i++)
        if (p[i].revents)
            return i;
    return -1;
}

void HIPortClose(int h) { close(h); }

/* Host launch number is 0, exit 77, as the other framework host checks. */
_Noreturn void HIPortUnsupported(const char *what)
{
    fflush(stdout);
    fprintf(stderr, "T0 UNSUPPORTED 0 %s\n", what);
    _exit(77);
}
