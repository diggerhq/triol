# Swift projected value in an ARM64 guest

This local integration test calls the AppIntents projected-value getter on
a Swift-allocated class instance. It tests the getter's reference identity
and ownership convention. It does not instantiate a full IntentParameter
or compare behavior with a Mac.

## Inputs

Use Linux x86-64, Bash, Python 3, Rust with the aarch64-unknown-none-softfloat
target, QEMU system AArch64 and LLVM 21.1.8 including Clang, ld64.lld and
ld.lld. Keep the external builds, store and fresh output directory outside
the checkout. No download, Apple SDK or reference device is required by
this test.

* `SWIFT_WORK` is the complete Swift 6.4.4 L15 build directory. In a
  separate checkout of #558 at `c16d86d5`, run
  `WORK="$SWIFT_WORK" bash runtime/swift/tools/build.sh` and
  `bash runtime/swift/check.sh "$SWIFT_WORK"`. This builds private
  compiler-rt version helpers and disables read-only static objects.
* `STORE` contains source-built ARM64 libraries under their install paths
  (e.g. `$STORE/usr/lib/libSystem.B.dylib`). See [I02](../../research/darling-userland/README.md)
  and the ordered paths in [vector.json](vector.json). Use the full local
  runtime with Objective-C, libc++ and the TLV-integrated libdyld. Measured
  SHA-256 prefixes were `07ec9871` for libSystem, `86d1d523` for libobjc
  and `bd8ee2eb` for libdyld. The order fixes the 16 MiB slide spacing.
* Supply two separate files for the last path in the vector. `L04` is the
  full local libsystem_kernel provider with the Tirol syscall and Mach
  wrappers, compatibility objects and guest support (`4413182b`).
  `ORIGINAL` is the I02 output
  `src/external/xnu/darling/src/libsystem_kernel/libsystem_kernel.dylib`
  (`e9474315`). These are external prerequisites. The small L04 test
  fixture alone cannot satisfy this store.

## Run

From this checkout's root, with absolute paths to the inputs, run

```sh
integration/swift-projection/check.sh \
  "$SWIFT_WORK" "$STORE" "$L04" "$ORIGINAL" "$NEW_OUTPUT"
```

The script builds the real getter with `--swift-core`, the client, both
host tools, the lookup interpreter and the standalone C05 kernel. It uses
the L15 libSystem link declaration by default. To repeat the earlier link
with libSystem current version 1 instead of 1351, set `LIBSYSTEM_TBD` to
the external L08 `runtime/tbd/libSystem.B.tbd`. Both runs load the same
actual libSystem. No linker declarations enter the guest.

The output includes private plan and launch JSON, RAM images, serial output
and QEMU register logs. Both launches require signature verification and
the large store. The only image changed between launches is libsystem_kernel.

## Evidence

On the positive path, the Swift client allocates ProbeBox(42). The assembly
bridge passes the reference in x20. The getter tail-calls swift_retain.
The client checks identity, increments the projected marker, then checks
for 43 through the original reference. Only this path returns 37.
The trace must show client entry, allocation, getter, retain and two
releases in order. The getter's x20 and the three reference-count calls'
x0 values must agree and be nonzero. Addresses come from the plan and
export tries so a relink can move code.

The original Darling control reaches EL0 but stops on its first Linux
`svc #0` at libsystem_kernel + `0x58e4c` before client entry. A timeout,
another fault, an early loader refusal or a normal exit fails the test.
The offset is specific to the measured build.

The initial run on main `64c1d336` used client `e65dc051` (L08 declaration),
getter library `7cae36d5` and scratch Swift Core `6205f081` built with the
frontend flag and private compiler-rt object. QEMU traced entry at
`0x100004afc`, allocation at `0x20201a0e8`, the getter at `0x201000408`,
retain at `0x20201ac50` and two releases at `0x20201a978`. All four object
arguments matched. The guest exited 37 after 71 EL0 traps. The original
control faulted at `0x22d058e4c` with no traced calls. The L15 declaration
produced client `b7e26723` and the same outcomes.
