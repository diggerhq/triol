"""Emit read-only integer constants in the build directory."""
from math import isqrt


def delta(d, a):
    # Q01-2 high-source SoftLight, including both intermediate roundings.
    fp = 1 << 24
    c = (d * fp + a // 2) // a
    if 4 * d > a:
        return isqrt(c * fp) - c
    q = 3 * fp - ((12 * fp - 16 * c) * c + fp // 2) // fp
    return (c * q + fp // 2) // fp


print("static const uint64_t reciprocal[] = {255ULL << 48,")
for a in range(1, 256):
    print(f"{((1 << 48) + a - 1) // a}ULL,")
print("};\nstatic const uint32_t soft_delta[] = {0,")
for a in range(1, 256):
    print(",".join(str(delta(d, a)) for d in range(a + 1)) + ",")
print("};")
