# C04-3 Darwin arm64 output

This adapter targets the output calls in [C01](../../fixtures/native/src/probe.c).
It belongs inside the protected C04 provider at /usr/lib/libSystem.B.dylib.
The coordinator owns shared linking and startup. Keep this provider exclusive
with any I04 replacement. General libc remains with L05.

The caller loads each external data symbol through a GOT slot, then reads
an eight-byte FILE pointer. Only pointer identity crosses this API. The private
objects need no Darwin FILE field offsets because the source never accesses
fields or inline stream macros. Each process gets its own writable data.
C05 must rebase the two initializers before user code runs. Output goes directly
to C04 write, so flushing a supported stream has no queued work.

The target compiler implements Apple's arm64 variadic ABI via builtins
(unnamed scalar arguments on the stack in eight-byte slots). See Apple's
[ARM64 calling conventions](https://developer.apple.com/documentation/xcode/writing-arm64-code-for-apple-platforms)
and the Clang-generated caller in the check. No SDK headers are needed.
