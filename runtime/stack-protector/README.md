# C04-2 Darwin arm64 stack protector

Run `runtime/stack-protector/check.sh` from the repository root. It uses the
repository Rust toolchain with aarch64-unknown-none-softfloat, Python 3.10+,
Clang, LLD, LLVM tools and qemu-system-aarch64. All images are generated locally.

## Integration contract

* C04 links `protector.S` alongside its existing object under
  `/usr/lib/libSystem.B.dylib`. The guard is an aligned eight-byte data export.
  Failure exits through A02 BSD 1 with project status 127. A returning syscall
  traps. General abort semantics remain with L05.
* C05 resolves the provider's `___stack_chk_guard` after fixups. Validate the
  entire aligned word in that image's private writable data. Before publishing
  the task or running dyld, call `initialize` on the fresh word with K10's source
  and presence flag. With a copy-based address space, read the word into a
  local, initialize it and copy it back. Discard the launch on any resolution,
  copy or initialization error. Report missing entropy as
  `T0 UNSUPPORTED k10 entropy_source`. Never reseed live frames.
* The shared C06 path uses C04’s `build-protected.sh` and C05’s
  `launch_protected`. The kernel supplies K10 entropy and handles a missing
  source with `T0 UNSUPPORTED <launch> entropy_source`. The legacy C04 ABI
  fixture and ordinary C05 launcher remain available for unprotected images.
  The test-only descriptor and guard samples below stay out of shared startup.

## Public evidence

The check uses C05's tstart, dyld and EL1 test harness. The host reads LLVM
symbol types and indirect slots and checks C05's actual mapped pointers and
page permissions. In the test descriptor only, words 14 and 15 carry the
validated guard VA and a source-disable flag. A linker wrapper calls K10
with QEMU RNDR after mapping and before the first eret. Only this disposable
harness emits a 32-bit sample for freshness checks. Six samples differed.
The dependency initializer observes the guard and protected main checks it
again. A test helper flips one bit between the end of the local array and
the frame record, trapping if it cannot find the saved guard.

On Linux x86_64, Rust 1.90.0, LLVM 19.1.7 and QEMU 11.1.2 both C05 slide sets
passed all four cases in `vectors.json`.

| Case | Expected and observed |
| --- | --- |
| Normal | READY, POST, exit 37 |
| Corrupt | READY, DAMAGED, exit 127 from the failure export without POST |
| Same corruption with compiler failure branch removed in a separate test build | READY, DAMAGED, POST, exit 37 |
| No entropy | T0 UNSUPPORTED k10 entropy_source before READY or any EL0 trap |

Host tests also reject exhausted reads, zero and repeated initialization.
The original public probe SHA-256 for this build is
`ea84f40fca412bfd9ec223ba09b68c11fd87a87e8bc35d009f53b7f848c07a91`.
