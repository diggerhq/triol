// SPDX-License-Identifier: Apache-2.0
// Original arc4random family for Darwin arm64 (K10-1). ChaCha20 (RFC 8439 block
// function) keystream, keyed from getentropy, with a fast key erasure rekey after
// every refill, a getentropy reseed every RESEED_REFILLS refills and after a pid
// change (fork). Single-threaded: no lock until libpthread lands (see README).
extern int getentropy(void *, __SIZE_TYPE__);
extern int getpid(void);
extern _Noreturn void abort(void);
_Static_assert(__CHAR_BIT__ == 8 && sizeof(unsigned) == 4, "requires 32-bit words");

typedef unsigned u32;
typedef __SIZE_TYPE__ size_t;

enum {
    SEED = 48,              // state words 4..15: key, block counter, nonce
    BLOCKS = 16,
    BUF = BLOCKS * 64,
    OUT = BUF - SEED,       // the tail of each refill becomes the next key
    RESEED_REFILLS = 1600,  // about 1.5 MiB between getentropy reseeds
};

static struct {
    u32 state[16];
    unsigned char buf[BUF];
    size_t have;            // unread bytes ending at buf + OUT
    u32 refills;            // refills left before the next getentropy reseed
    int pid;
    int seeded;
} rs;

static u32 load(const unsigned char *p) {
    return (u32)p[0] | (u32)p[1] << 8 | (u32)p[2] << 16 | (u32)p[3] << 24;
}

static u32 rotl(u32 v, int c) {
    return v << c | v >> (32 - c);
}

#define QR(a, b, c, d) \
    (x[a] += x[b], x[d] = rotl(x[d] ^ x[a], 16), \
     x[c] += x[d], x[b] = rotl(x[b] ^ x[c], 12), \
     x[a] += x[b], x[d] = rotl(x[d] ^ x[a], 8),  \
     x[c] += x[d], x[b] = rotl(x[b] ^ x[c], 7))

static void block(unsigned char out[64]) {
    u32 x[16];
    for (int i = 0; i < 16; ++i) x[i] = rs.state[i];
    for (int i = 0; i < 10; ++i) {
        QR(0, 4, 8, 12); QR(1, 5, 9, 13); QR(2, 6, 10, 14); QR(3, 7, 11, 15);
        QR(0, 5, 10, 15); QR(1, 6, 11, 12); QR(2, 7, 8, 13); QR(3, 4, 9, 14);
    }
    for (int i = 0; i < 16; ++i) {
        u32 v = x[i] + rs.state[i];
        out[4 * i] = (unsigned char)v;
        out[4 * i + 1] = (unsigned char)(v >> 8);
        out[4 * i + 2] = (unsigned char)(v >> 16);
        out[4 * i + 3] = (unsigned char)(v >> 24);
    }
    ++rs.state[12]; // RFC 8439: 32-bit block counter
}

static void wipe(volatile unsigned char *p, size_t n) {
    while (n--) *p++ = 0;
}

static void setkey(const unsigned char *seed) {
    rs.state[0] = 0x61707865; // "expand 32-byte k"
    rs.state[1] = 0x3320646e;
    rs.state[2] = 0x79622d32;
    rs.state[3] = 0x6b206574;
    for (int i = 0; i < 12; ++i) rs.state[4 + i] = load(seed + 4 * i);
}

// Never fall back to predictable bytes: without entropy the caller dies.
static void stir(int pid) {
    unsigned char seed[SEED];
    if (getentropy(seed, sizeof seed) != 0) abort();
    setkey(seed);
    wipe(seed, sizeof seed);
    wipe(rs.buf, sizeof rs.buf);
    rs.have = 0;
    rs.refills = RESEED_REFILLS;
    rs.pid = pid;
    rs.seeded = 1;
}

static void refill(void) {
    if (rs.refills == 0) stir(rs.pid);
    --rs.refills;
    for (int i = 0; i < BLOCKS; ++i) block(rs.buf + 64 * i);
    // Fast key erasure: the tail keys the next refill and is never handed out.
    setkey(rs.buf + OUT);
    wipe(rs.buf + OUT, SEED);
    rs.have = OUT;
}

static void take(unsigned char *out, size_t n) {
    int pid = getpid();
    if (!rs.seeded || pid != rs.pid) stir(pid);
    while (n) {
        if (rs.have == 0) refill();
        size_t k = n < rs.have ? n : rs.have;
        unsigned char *src = rs.buf + OUT - rs.have;
        for (size_t i = 0; i < k; ++i) out[i] = src[i];
        wipe(src, k);
        rs.have -= k;
        out += k;
        n -= k;
    }
}

u32 arc4random(void) {
    unsigned char b[4];
    take(b, sizeof b);
    return load(b);
}

void arc4random_buf(void *buf, size_t n) {
    take(buf, n);
}

// Rejection sampling: draws below 2^32 mod n would bias r % n, so they are redrawn.
u32 arc4random_uniform(u32 n) {
    if (n < 2) return 0;
    u32 min = -n % n;
    for (;;) {
        u32 r = arc4random();
        if (r >= min) return r % n;
    }
}
