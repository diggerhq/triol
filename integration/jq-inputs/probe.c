// Original freestanding arm64 caller. SHA-256 per FIPS 180-4 sections 4–6.
extern int open(const char *, int, ...);
extern long read(int, void *, unsigned long);
extern int close(int);
extern long write(int, const void *, unsigned long);
extern int *__error(void);
extern long c06_pid_seen(void);

typedef unsigned int u32;
typedef unsigned char byte;
_Static_assert(sizeof(u32) == 4, "SHA-256 word size");

static u32 ror(u32 x, unsigned n) { return (x >> n) | (x << (32 - n)); }

static void compress(u32 s[8], const byte block[64]) {
    static const u32 k[] = {
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2};
    u32 w[64];
    for (int i = 0; i < 16; ++i) {
        const byte *p = block + 4 * i;
        w[i] = (u32)p[0] << 24 | (u32)p[1] << 16 | (u32)p[2] << 8 | p[3];
    }
    for (int i = 16; i < 64; ++i) {
        u32 x = w[i - 15], y = w[i - 2];
        w[i] = w[i - 16] + (ror(x, 7) ^ ror(x, 18) ^ (x >> 3)) + w[i - 7] +
               (ror(y, 17) ^ ror(y, 19) ^ (y >> 10));
    }
    u32 a = s[0], b = s[1], c = s[2], d = s[3], e = s[4], f = s[5], g = s[6], h = s[7];
    for (int i = 0; i < 64; ++i) {
        u32 t = h + (ror(e, 6) ^ ror(e, 11) ^ ror(e, 25)) + ((e & f) ^ (~e & g)) + k[i] + w[i];
        u32 u = (ror(a, 2) ^ ror(a, 13) ^ ror(a, 22)) + ((a & b) ^ (a & c) ^ (b & c));
        h = g;
        g = f;
        f = e;
        e = d + t;
        d = c;
        c = b;
        b = a;
        a = t + u;
    }
    s[0] += a;
    s[1] += b;
    s[2] += c;
    s[3] += d;
    s[4] += e;
    s[5] += f;
    s[6] += g;
    s[7] += h;
}

static int report(int fd, const char *name) {
    u32 s[] = {0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
               0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19};
    byte block[64];
    unsigned long size = 0;
    unsigned used = 0;
    for (;;) {
        long n = read(fd, block + used, 64 - used);
        if (n < 0 || n > 64 - used || size + n > 0xffffffffUL)
            return 1;
        if (!n)
            break;
        size += n;
        used += n;
        if (used == 64) {
            compress(s, block);
            used = 0;
        }
    }
    block[used++] = 0x80;
    if (used > 56) {
        while (used < 64)
            block[used++] = 0;
        compress(s, block);
        used = 0;
    }
    while (used < 56)
        block[used++] = 0;
    for (int i = 0; i < 8; ++i)
        block[63 - i] = (size * 8) >> (8 * i);
    compress(s, block);

    char line[96], digits[10];
    int pos = 0, count = 0;
    while (*name)
        line[pos++] = *name++;
    line[pos++] = ' ';
    do {
        digits[count++] = '0' + size % 10;
        size /= 10;
    } while (size);
    while (count)
        line[pos++] = digits[--count];
    line[pos++] = ' ';
    for (int i = 0; i < 8; ++i)
        for (int j = 28; j >= 0; j -= 4)
            line[pos++] = "0123456789abcdef"[(s[i] >> j) & 15];
    line[pos++] = '\n';
    return write(1, line, pos) != pos;
}

int main(void) {
    if (c06_pid_seen() == 3)
        return 37;
    if (report(0, "stdin"))
        return 1;
    if (open("absent.json", 0) != -1 || *__error() != 2)
        return 2;
    int fd = open("in.json", 0);
    if (fd == -1)
        return *__error() == 2 ? 0 : 3;
    if (report(fd, "in.json") || close(fd))
        return 4;
    return 0;
}
