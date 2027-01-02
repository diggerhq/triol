# Strict receive guards and voucher release

Use unwrapped LLVM 21.1.8 for cross-compilation, the repo Rust toolchain,
QEMU aarch64 and the historical objects used by #795, #799 and #806.
Run from the repository root with a fresh scratch directory.

```bash
set -eu
out=$(mktemp -d)
git fetch origin pull/795/head pull/799/head pull/806/head
git show a1663f3a77098d743c3018a2f3115efebce57b29:research/cocotron-appkit/link/ownership_sdk.sh > "$out/ownership.sh"
bash "$out/ownership.sh" "$out/owner"
bash research/cocotron-appkit/link/guard_sdk.sh "$out/owner" "$out/guard"
python3 -IB runtime/start/harness/port_guard/check.py "$out/owner" "$out/guard" "$out/run"
sh kernel/mach/check.sh
```

To use an existing #806 output, start at guard_sdk.sh. In a fresh SDK
overlay replace only usr/lib/system/libsystem_kernel.dylib with
guard/libsystem_kernel.dylib. Keep the libSystem umbrella unchanged.
The 963-export baseline (754e1ec5) gains only _mach_port_guard and
_mach_voucher_deallocate. The resulting image SHA-256 is
`f33c59dffaabeb85199bf19673b61fd95376eae18b84e4e310ff6f67f861dfda`.

## Scope and evidence

Original Apache-2.0 implementation and probe. Interface facts come from
L04's recorded trap table and the public wrappers built by #806.
Call sequences observed in darlinghq/darling-webkit at
30ac25c3dc8b3ddf0b06ae46f83d0097aa4becb1, Source/WebKit/Platform/IPC
(BSD-licensed caller files, no source copied):

- cocoa/ConnectionCocoa.mm installs a strict pointer-sized guard on a
  receive right. Teardown unguards it before a receive decrement.
  darwin/MachPort.mm falls back to ordinary receive allocation.
- cocoa/ImportanceAssertion.h releases one non-null voucher send right
  taken from a message.

C05 Unix implements strict guard (-41), unguard (-42) and the receive
decrement (-19). Construction and explicit guard share the IPC port state.
A mismatched context returns an error without delivering EXC_GUARD.
Non-strict guards, immovable connection construction, voucher creation,
voucher transport and importance donation remain outside this test.

The signed client binds directly to the resulting kernel dylib alongside
C04 libSystem and seeds mach_task_self_ from task_self_trap. The original
image fails strict linking on exactly the two names. Both QEMU layouts
exited 37 after 64 cycles (1,219 EL0 traps, zero EL1 traps each).
The guest checks wrong-task, send-only, duplicate, high-bit mismatch,
destroy, receive decrement and stale-name cases. Two local send references
exercise the voucher release path. One must remain and a third drop must
fail. F04 separately checks receive transfer and cross-task rejection.
This is a focused SDK guest probe, not a WebKit or XPC run.
