// SPDX-License-Identifier: Apache-2.0
extern int __renameat(int, const char *, int, const char *);
extern int __renameatx_np(int, const char *, int, const char *, unsigned);
extern int __gettimeofday(void *, void *);
extern int fsetattrlist(int, const void *, const void *, unsigned long, unsigned);

int renameat(int src, const char *from, int dst, const char *to) {
    return __renameat(src, from, dst, to);
}

int renameatx_np(int src, const char *from, int dst, const char *to, unsigned flags) {
    return __renameatx_np(src, from, dst, to, flags);
}


struct file_time { long sec, nsec; };

int futimens(int fd, const struct file_time *times) {
    // ATTR_CMN_MODTIME precedes ATTR_CMN_ACCTIME on the wire.
    unsigned attrs[6] = {5};
    struct file_time values[2];
    unsigned count = 0;
    struct { long sec; int usec; } now;
    if (!times || times[0].nsec == -1 || times[1].nsec == -1) {
        if (__gettimeofday(&now, 0)) return -1;
    }
    for (int i = 1; i >= 0; --i) {
        long ns = times ? times[i].nsec : -1;
        if (ns == -2) continue; // UTIME_OMIT
        if (ns == -1) {
            values[count].sec = now.sec;
            values[count].nsec = now.usec * 1000L;
        } else {
            if (ns < 0 || ns >= 1000000000) {
                *__error() = 22;
                return -1;
            }
            values[count] = times[i];
        }
        attrs[1] |= i ? 0x400 : 0x1000;
        ++count;
    }
    return fsetattrlist(fd, attrs, values, count * sizeof(values[0]), 0);
}
