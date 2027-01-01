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

## Build and evidence

Run `runtime/stdio/check.sh` from the root with Rust 1.90.0 and the
aarch64-unknown-none-softfloat target, Clang/LLD/LLVM 19, Python 3 and
qemu-system-aarch64. The isolated build relinks C04's two objects with
`stdio.o` under the same install name. For shared integration add that object
to the protected link only. No extra startup callback is needed. C05 must
continue to supply the stack guard before initializers.

On x86-64 Linux with LLVM 19.1.7 and QEMU 11.1.2, all ten vectors passed
at each C05 layout. The host checks LLVM symbols and actual mapped GOT
entries, follows each relocated stream pointer and checks its writable
object and fd. The C04-2 test wrapper seeds the guard before EL0. A dependency
initializer and compiler-protected main check the same nonzero value.
Test-only descriptor flags above bit 7 select write fault injection.
The EL1 harness checks the user range before reading it and records each
write in hex by fd. The grader rejects swapped records and a missing final
byte on every nonempty run.

Five public C01 records supply arguments and expected stream bytes only.
The caller exercises echo, UTF-8 byte formatting, error text and 100000
bytes ending in a short block. Synthetic runs exercise mixed streams,
binary data, return values, flush, short writes, incomplete elements,
EBADF, zero progress and overflow. Unsupported formats and foreign streams
raise SVC 0xc043 (B02 `T0 UNSUPPORTED 1 svc_49219` in this harness), then
trap if resumed. Supported conversions are %s, %d, %zd, %zu, %lu, %02x
and %08x. As in C, pointers and argument types must be valid.

C04, C04-2 and C06 passed separately on the unchanged shared path. This
test uses C05's test launcher and C04-2 seed wrapper, not a shared C06
deployment. No frozen executable, private replay, exit-status equivalence
with C01, general FILE ABI, C07 or L05 claim.
