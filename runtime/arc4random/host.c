// SPDX-License-Identifier: Apache-2.0
// Host checks of arc4random.c with the host's getentropy, getpid and fork.
//   host chi       chi-square of arc4random_uniform at n = 10 and n = 3 * 2^30
//   host fork      parent and child draw different bytes after fork
//   host vector    with a fixed getentropy, the first block is RFC 8439 2.3.2
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>
unsigned arc4random_uniform(unsigned);
void arc4random_buf(void *, size_t);

#ifdef FIXED_ENTROPY
int getentropy(void *buf, size_t n) {
    static const unsigned char rfc[48] = {
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
        24, 25, 26, 27, 28, 29, 30, 31, 1, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 0x4a, 0, 0, 0, 0};
    if (n != sizeof rfc) return -1;
    memcpy(buf, rfc, n);
    return 0;
}
#endif

// Chi-square over k bins; `bin` maps a draw of arc4random_uniform(n) to a bin.
static int chi(const char *name, unsigned n, unsigned k, unsigned long div, double limit) {
    enum { DRAWS = 600000 };
    unsigned long count[16] = {0};
    for (int i = 0; i < DRAWS; ++i) {
        unsigned v = arc4random_uniform(n);
        if (v >= n) return printf("FAIL %s out of range %u\n", name, v), 1;
        ++count[v / div];
    }
    double e = (double)DRAWS / k, x = 0;
    for (unsigned i = 0; i < k; ++i) x += (count[i] - e) * (count[i] - e) / e;
    printf("%s %s chi2=%.2f df=%u limit=%.2f\n", x < limit ? "ok" : "FAIL", name, x, k - 1, limit);
    return x >= limit;
}

int main(int argc, char **argv) {
    const char *what = argc > 1 ? argv[1] : "";
    if (!strcmp(what, "chi")) {
        // Limits are the chi-square 0.999 quantiles (df 9: 27.88, df 2: 13.82).
        int bad = chi("uniform_10", 10, 10, 1, 27.88);
        return bad | chi("uniform_3x2^30", 3u << 30, 3, 1ul << 30, 13.82);
    }
    if (!strcmp(what, "fork")) {
        unsigned char a[32], b[32];
        arc4random_buf(a, 1); // seed before fork
        int fd[2];
        if (pipe(fd)) return 2;
        pid_t pid = fork();
        if (pid == 0) {
            arc4random_buf(b, sizeof b);
            _exit(write(fd[1], b, sizeof b) != sizeof b);
        }
        arc4random_buf(a, sizeof a);
        int status;
        if (read(fd[0], b, sizeof b) != sizeof b || waitpid(pid, &status, 0) != pid || status) return 2;
        int same = !memcmp(a, b, sizeof a);
        printf("%s fork_reseed\n", same ? "FAIL" : "ok");
        return same;
    }
    if (!strcmp(what, "vector")) {
        unsigned char a[16];
        static const unsigned char want[16] = {0x10, 0xf1, 0xe7, 0xe4, 0xd1, 0x3b, 0x59, 0x15,
                                               0x50, 0x0f, 0xdd, 0x1f, 0xa3, 0x20, 0x71, 0xc4};
        arc4random_buf(a, sizeof a);
        int bad = memcmp(a, want, sizeof a) != 0;
        printf("%s rfc8439_block0\n", bad ? "FAIL" : "ok");
        return bad;
    }
    return 2;
}
