# D03-1 · jq 1.8.2 import closure

The D03-1 worker owns this inventory for D03 and D03-3. The shared
[brief](../../first-wave/next/D03-1.md) stays coordinator-owned.

D01 pins the unchanged arm64 executable. Its only load command for a library
names `/usr/lib/libSystem.B.dylib`. Use the protected C04 build consumed by
C06 (see `integration/dynamic/fixtures/build.sh`). An export in a standalone
library such as L12's libsystem_m cannot satisfy this ordinal without a
re-export. A matching name alone cannot establish ABI or runtime behavior.

## Reproduce

From the repository root on Linux with Python 3.10+, curl, sha256sum, clang,
ld64.lld and LLVM tools (including llvm-readtapi) on PATH, run

```sh
research/jq-closure/check.sh          # compare both reports byte for byte
research/jq-closure/check.sh --write  # regenerate after reviewing input changes
```

Each invocation acquires [jq](https://github.com/jqlang/jq/releases/tag/jq-1.8.2)
with A03's recipe and checks the D01 corpus digest before inspection. See the
[A03 manifest](../targets/manifests/jq-1.8.2-macos-arm64.json) for release
and licence evidence. The binary is never executed. It, the C04 build and
the scratch TBD live only in a temporary directory.

[closure.json](closure.json) and [closure.md](closure.md) preserve zero-based
chained import order, weak flags and one-based library ordinals from A03's
machoprobe. Dylib versions are from jq's load command. We cross-check the
full symbol multiset with llvm-nm, check the provider's install name and
match exact external definitions including leading underscores and suffixes.
The control converts the linked provider to TBD v4, checks export equality,
removes `_strlen` and requires just that row to become missing.

C02 supplies families, not export evidence. C04 owns the combined image.
For missing names, likely_owner suggests where to look for an implementation
even if the remaining work is linking it into C04. L04 covers syscall wrappers,
L06 pthreads, L06-1 memory primitives, L07 allocation, L12 math and L01 TLV.
L05 is the libc default. These are routing suggestions, not acceptance claims.
