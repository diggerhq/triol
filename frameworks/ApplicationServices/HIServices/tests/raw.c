/* Forged accessibility client (test configuration only): speaks wire v0 to
 * an app endpoint directly, skipping the library's own trust check, and
 * prints the reply. An untrusted peer must get -25211 (kAXErrorAPIDisabled)
 * from the target app itself. Independent of Wire.c.
 *   raw <pid>            forged AXWindows query
 *   raw tap              forged event-tap registration
 *   raw inject <key>     key down+up through the X04 stub (hex kVK code) */
#define _GNU_SOURCE
#include "hostports.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int readLine(int fd, char *buf, size_t max)
{
    size_t n = 0;
    while (n < max - 1) {
        ssize_t r = read(fd, buf + n, 1);
        if (r <= 0 || buf[n] == '\n')
            break;
        n++;
    }
    buf[n] = 0;
    printf("raw: %s\n", buf);
    return 0;
}

int main(int argc, char **argv)
{
    char name[32], buf[1024];
    if (argc == 3 && !strcmp(argv[1], "inject")) {
        /* X04 stub: a hardware key press and release enters at the HID
         * location, as the virtio-input translator would post it */
        int fd = HostConnect("events");
        int n = snprintf(buf, sizeof buf,
                         "v0 I 0 t=10 k=%s f=100\nv0 I 0 t=11 k=%s f=100\n",
                         argv[2], argv[2]);
        return fd < 0 || write(fd, buf, (size_t)n) != n;
    }
    if (argc == 2 && !strcmp(argv[1], "tap")) {
        /* forged tap registration: session tap, key down mask */
        int fd = HostConnect("events");
        const char *t = "v0 T 1 1 0 0 400\n";
        if (fd < 0 || write(fd, t, strlen(t)) != (ssize_t)strlen(t))
            return 4;
        return readLine(fd, buf, sizeof buf);
    }
    if (argc != 2)
        return 2;
    snprintf(name, sizeof name, "ax.%s", argv[1]);
    int fd = HostConnect(name);
    if (fd < 0)
        return 3;
    /* Q 1: AXWindows of the application element, "AXWindows" in hex */
    const char *q = "v0 Q 1 0 415857696e646f7773\n";
    if (write(fd, q, strlen(q)) != (ssize_t)strlen(q))
        return 4;
    return readLine(fd, buf, sizeof buf);
}
