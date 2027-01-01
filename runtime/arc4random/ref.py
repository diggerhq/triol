"""Independent model of the K10-1 provider and the stub's test-seed source.

Written from RFC 8439 and README.md, not from arc4random.c. guest.py compares the
guest's stdout with this model, segment by segment, and names the first that differs.
"""
import struct

MASK = 0xFFFFFFFF
SEED, BLOCKS, RESEED_REFILLS = 48, 16, 1600
OUT = BLOCKS * 64 - SEED
# RFC 8439 section 2.3.2: first 16 bytes of the serialized block.
RFC8439_232 = bytes.fromhex("10f1e7e4d13b5915500fdd1fa32071c4")
RFC_STATE = bytes(range(32)) + bytes.fromhex("01000000" "000000090000004a00000000")


def chacha_block(words):
    x = list(words)

    def qr(a, b, c, d):
        for s, t, u, r in ((a, b, d, 16), (c, d, b, 12), (a, b, d, 8), (c, d, b, 7)):
            x[s] = (x[s] + x[t]) & MASK
            v = x[u] ^ x[s]
            x[u] = ((v << r) | (v >> (32 - r))) & MASK

    for _ in range(10):
        qr(0, 4, 8, 12); qr(1, 5, 9, 13); qr(2, 6, 10, 14); qr(3, 7, 11, 15)
        qr(0, 5, 10, 15); qr(1, 6, 11, 12); qr(2, 7, 8, 13); qr(3, 4, 9, 14)
    return struct.pack("<16I", *((a + b) & MASK for a, b in zip(x, words)))


def test_seed():
    """The stub's source: RFC 8439 state words first, then splitmix64(index)."""
    k = 0
    while True:
        if k < 6:
            yield RFC_STATE[8 * k:8 * k + 8]
        else:
            z = (k * 0x9E3779B97F4A7C15) & (2**64 - 1)
            z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & (2**64 - 1)
            z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & (2**64 - 1)
            yield struct.pack("<Q", z ^ (z >> 31))
        k += 1


class Provider:
    def __init__(self, words):
        self.words = words
        self.key(self._entropy())
        self.buf, self.refills = b"", RESEED_REFILLS

    def _entropy(self):
        return b"".join(next(self.words) for _ in range(SEED // 8))

    def key(self, seed):
        self.state = list(struct.unpack("<4I", b"expand 32-byte k")) + list(struct.unpack("<12I", seed))

    def refill(self):
        if self.refills == 0:
            self.key(self._entropy())
            self.refills = RESEED_REFILLS
        self.refills -= 1
        out = b""
        for _ in range(BLOCKS):
            out += chacha_block(self.state)
            self.state[12] = (self.state[12] + 1) & MASK
        self.key(out[OUT:])
        self.buf = out[:OUT]

    def buf_(self, n):
        got = b""
        while len(got) < n:
            if not self.buf:
                self.refill()
            k = min(n - len(got), len(self.buf))
            got, self.buf = got + self.buf[:k], self.buf[k:]
        return got

    def u32(self):
        return struct.unpack("<I", self.buf_(4))[0]

    def uniform(self, n):
        if n < 2:
            return 0
        low = (2**32 - n) % n
        while True:
            r = self.u32()
            if r >= low:
                return r % n


def segments():
    """caller.c's NORMAL draws, in order, as (name, expected stdout bytes)."""
    p = Provider(test_seed())
    yield "rfc8439_block0", p.buf_(64)
    yield "arc4random_words", struct.pack("<4I", *(p.u32() for _ in range(4)))
    yield "uniform_rejection", struct.pack("<32I", *(p.uniform(3 << 30) for _ in range(32)))
    yield "uniform_10", struct.pack("<16I", *(p.uniform(10) for _ in range(16)))
    big = b""
    for _ in range(24):
        big = p.buf_(65536)
    yield "rekey_after_reseed", big[-64:]


if __name__ == "__main__":
    # RFC 8439 2.3.2 full block as a self-test of chacha_block.
    words = list(struct.unpack("<4I", b"expand 32-byte k")) + list(struct.unpack("<12I", RFC_STATE))
    assert chacha_block(words).hex() == (
        "10f1e7e4d13b5915500fdd1fa32071c4c7d1f4c733c068030422aa9ac3d46c4e"
        "d2826446079faa0914c2d705d98b02a2b5129cd1de164eb9cbd083e8a2503c4e")
    for name, data in segments():
        print(name, data[:16].hex())
