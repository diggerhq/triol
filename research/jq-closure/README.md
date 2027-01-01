# D03-1 · jq 1.8.2 import closure

The D03-1 worker owns this inventory for D03 and D03-3. The shared
[brief](../../first-wave/next/D03-1.md) stays coordinator-owned.

D01 pins the unchanged arm64 executable. Its only load command for a library
names `/usr/lib/libSystem.B.dylib`. Use the protected C04 build consumed by
C06 (see `integration/dynamic/fixtures/build.sh`). An export in a standalone
library such as L12's libsystem_m cannot satisfy this ordinal without a
re-export. A matching name alone cannot establish ABI or runtime behavior.
