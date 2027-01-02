// SPDX-License-Identifier: Apache-2.0
// Public test executable, compiled without builtins or SDK headers. The draws in
// NORMAL match ref.py's segments() one for one.
typedef unsigned u32;
extern u32 arc4random(void);
extern void arc4random_buf(void *, __SIZE_TYPE__);
extern u32 arc4random_uniform(u32);
extern long write(int, const void *, __SIZE_TYPE__);
extern long c06_pid_seen(void);

#define CHECK(test) do { if (!(test)) return __LINE__; } while (0)
#define PUT(a) CHECK(write(1, a, sizeof a) == (long)sizeof a)

int main(void) {
    if (c06_pid_seen() == 3) return 37;
    unsigned char block[64];
    arc4random_buf(block, sizeof block);
    PUT(block);
    u32 words[4], rejection[32], ten[16];
    for (int i = 0; i < 4; ++i) words[i] = arc4random();
    PUT(words);
    for (int i = 0; i < 32; ++i) rejection[i] = arc4random_uniform(3u << 30);
    PUT(rejection);
    for (int i = 0; i < 16; ++i) CHECK((ten[i] = arc4random_uniform(10)) < 10);
    PUT(ten);
    CHECK(arc4random_uniform(0) == 0 && arc4random_uniform(1) == 0);
    // 24 * 64 KiB crosses the 1600 * 976 byte reseed point once.
    static unsigned char big[65536];
    for (int i = 0; i < 24; ++i) arc4random_buf(big, sizeof big);
    CHECK(write(1, big + sizeof big - 64, 64) == 64);
    return 0;
}
