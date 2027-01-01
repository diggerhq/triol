// SPDX-License-Identifier: Apache-2.0
// Query this process only. Never print raw entitlement bytes.
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/types.h>
#include <unistd.h>

extern int csops(pid_t, unsigned int, void *, size_t);

enum { STATUS = 0, XML = 7, DER = 16, SENTINEL = 0xa5 };

static void observe(unsigned int op, size_t size) {
    unsigned char data[4096];
    memset(data, SENTINEL, sizeof data);
    const pid_t me = getpid();
    errno = 0;
    const int rc = csops(me, op, data, size);
    const int saved = errno;

    size_t changed = 0, zero = 0;
    unsigned head = 0;
    for (size_t i = 0; i < size; ++i) {
        if (data[i] != SENTINEL) {
            ++changed;
            if (i < 8) head |= 1u << i;
        }
        if (data[i] == 0) ++zero;
    }
    printf("{\"op\":%u,\"size\":%zu,\"rc\":%d,\"errno\":%d,"
           "\"changed\":%zu,\"zero\":%zu,\"head_mask\":%u",
           op, size, rc, saved, changed, zero, head);
    if (op == STATUS && rc == 0) {
        uint32_t flags;
        memcpy(&flags, data, sizeof flags);
        printf(",\"flags\":\"%08x\"", (unsigned)flags);
    }
    puts("}");
}

int main(void) {
    observe(STATUS, 4);
    observe(XML, 8);
    observe(XML, 4096);
    observe(DER, 8);
    observe(DER, 4096);
    return 0;
}
