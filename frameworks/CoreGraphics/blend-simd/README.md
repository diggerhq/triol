# Q01-2-1 | CG blend spans

This separate C11 archive uses the Q01-2 header and replaces the baseline
archive at link time. No caller or shared build changes. Inputs must be
premultiplied RGBA8 as specified in that header. The reciprocal and SoftLight
tables rely on each color byte being at most its alpha. The portable path
uses GCC/Clang vector extensions on little-endian targets. AArch64 uses NEON.

From this directory on x86-64 Linux with GCC, binutils, Python 3, the Debian
AArch64 cross compiler and libc, and qemu-user, run `./check.sh`. To build
just the archive in a fresh directory:

```sh
sha256sum -c pin.sha256
out=$(mktemp -d)
python3 tables.py > "$out/tables.h"
gcc -std=c11 -O3 -I../blend/include -I"$out" -c fast.c -o "$out/fast.o"
ar rcs "$out/libblend-simd.a" "$out/fast.o"
```

The sibling implementation is included read-only to reuse the HSL clipping
and saturation helpers, layer routines, unchanged modes, opaque Normal and
short tails. Layer end still calls the baseline span internally. As in Q01-2,
configure the global SIMD switch before concurrent drawing.

## Verification

Q01-2 merged as #378. The header, scalar implementation and grid match
364fc75af196264d4b7a5e7fd02d35365ead053a. The test links a second copy
with SIMD disabled and public names changed. It compares both pixel and span
output to scalar pixels with zero tolerance. The grid retains Q01-2's loop
and random stream, batching by global alpha. In mutant builds it repeats
each input across four lanes to expose the first mismatch in input order.
The two expected FAIL lines are frozen in negative.txt. Any different failure
or a surviving mutant fails the script.

Recorded runs used `./check.sh x86_64` (AMD EPYC 9V45, GCC 13.3) and
`./check.sh aarch64` (Debian trixie GCC 14.2, qemu-aarch64 10.0.13,
non-native). The unaligned, solid and in-place checks and ordered controls
were also run separately on both targets (edges logs). Each grid covers
6,699,350 pixels per mode including two million random pairs.

The benchmark uses Q01-2's seeded 512×512 workload, best of three windows
of at least 80 ms including destination reset, with both versions built at
-O3. Each group of columns gives new and scalar Mpix/s followed by their
ratio. Full uses alpha 255 and no mask. AA uses alpha 128 and varying
coverage. On this host the seven slow modes improved 1.35–2.37× full and
1.30–2.11× AA. Covered DestinationOver measured 0.94×. Shared-host timing
varies. QEMU timings describe emulation only and establish no native Arm
performance claim. This checks agreement with Tirol, not Apple rendering.
