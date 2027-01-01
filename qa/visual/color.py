"""sRGB -> Oklab conversion and a perceptual distance.

Oklab is a published, freely usable perceptual colour space (Björn Ottosson,
2020). The formulas below are written from its public definition. Distances are
scaled so that black vs white is 100.
"""
from __future__ import annotations

import math

_LIN = [((c / 255) / 12.92) if c / 255 <= 0.04045 else (((c / 255) + 0.055) / 1.055) ** 2.4 for c in range(256)]


def _cbrt(v: float) -> float:
    return math.copysign(abs(v) ** (1 / 3), v)


def oklab_linear(r: float, g: float, b: float) -> tuple[float, float, float]:
    l = _cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b)
    m = _cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b)
    s = _cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b)
    return (100 * (0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s),
            100 * (1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s),
            100 * (0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s))


def lab_image(px: bytes | bytearray, n: int) -> list[tuple[float, float, float]]:
    """Oklab of every RGBA pixel, alpha-composited over mid grey.

    Compositing over one fixed backdrop keeps the metric a true distance;
    transparent pixels of different colour compare equal, which is what a
    screen shows.
    """
    cache: dict[int, tuple[float, float, float]] = {}
    out = []
    bg = _LIN[128]
    for i in range(n):
        o = i * 4
        key = px[o] | px[o + 1] << 8 | px[o + 2] << 16 | px[o + 3] << 24
        v = cache.get(key)
        if v is None:
            a = px[o + 3] / 255
            v = oklab_linear(*(_LIN[px[o + k]] * a + bg * (1 - a) for k in range(3)))
            cache[key] = v
        out.append(v)
    return out


def dist(p: tuple[float, float, float], q: tuple[float, float, float]) -> float:
    return math.sqrt((p[0] - q[0]) ** 2 + (p[1] - q[1]) ** 2 + (p[2] - q[2]) ** 2)
