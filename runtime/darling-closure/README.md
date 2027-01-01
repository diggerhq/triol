# Darling L04 integration experiment

The fresh 43-image echo store in #503 had 27 direct libsystem_kernel
imports missing after combining #372 with #428. This experiment links the
same objects with the additional providers under one install name. Nothing
is installed or copied into the original store. No original images or
reference binaries ship here.

## Reproduce

Use a full Git checkout containing both immutable prerequisite commits.
In a shallow checkout fetch the two PR heads first and check the hashes.
The build reads the objects with git archive and git show.

- #372 f8240ddce06d35a904e6fde3f7a890c116bf2394 expanded public wrappers
- #428 4ba397a828f0b255803c00224e4f7de4b8b72c3f private adapters

With Python 3, LLVM 21 (clang, lld, llvm-objdump and llvm-nm), Git and
qemu-aarch64 on PATH, from this directory run

```sh
python3 -I check.py
./build.sh "$(mktemp -d)"
```

The second command retains both the expanded provider and closure.dylib
in the chosen scratch directory. Point the disposable store's existing
/usr/lib/system/libsystem_kernel.dylib entry at closure.dylib. Do not
change the frozen #430 archive. The test checks that all 30 import addresses
are distinct, verifies branch destinations and refusal sequences in the
linked Mach-O, links an address consumer, hides six providers individually
and checks each corresponding link fails. The two string routines and both shm_open mode paths are
executed by the freestanding arm64 unit test.

## Implementation boundary

- Two private hooks, sandbox state and process responsibility, use explicit
  unsupported selectors 60100 and 60101. Neither returns success. The first
  needs per-process state and the second an initialized output PID.
- Of 25 Darwin names, seven forward to BSD entries (including Darwin
  openat and shm_open variadic mode handling) and two to Mach traps in the pinned provider.
  These are direct routes only. Kernel service coverage and Mach message
  fallback are outside this test. Two MIG string helpers bound the copy,
  terminate it, and optionally zero-fill the tail.
- The remaining 14 Darwin operations issue distinct unsupported selectors
  60102 through 60115 and BRK on return. See closure.S. No assumed success
  for spawn attributes, dirty tracking, special reply ports or other
  unimplemented services. #428's own host-only decisions still apply.

## Indirect libSystem imports

The 28th name is a lazy import of libc++.1 via libSystem. llvm-objdump
shows _utimensat at 0xb05e0 in __DATA_CONST,__la_symbol_ptr. Walking
the 37 images in the umbrella and its re-exports left just this name
unresolved in the fresh echo store. Selector 60116 explicitly refuses
it. No file timestamp service is implemented. Hiding this export alone
must also break the consumer link.

With LLVM 21 here, the expanded provider digest was
20a0d01afbc24e264d2ccfe1d1f89908eeb026703ac26298a9ced5cb3be61790 and
the 28-name closure digest at 08e73d62 was
a9032a0739a776344937721301d835a744b709522a3c9e92d6c03c70673e28e3.

The 45-image ls store also needs two lazy libutil1.0 imports via
libSystem. _posix_spawn_file_actions_addopen (0xc190) and
_posix_spawnattr_setbinpref_np (0xc1b0) use selectors 60117 and 60118.
Both fail closed. The link test hides each in turn. No spawn state is
modified. In the C05 snapshot harness an unsupported selector can fault
at BRK 0x4c05, as observed for _utimensat in the 28-name build.

With these two additions the LLVM 21 digest is
1f0c79ca157422e3c587a3e6d24be707d008459e90a7bfe9832c80c6ea93d531.
Using #510 7c3351a2 plus #511 6feac137 and tstart --aliases
--verify-signatures with 16 MiB spacing, echo, jq and cat stop at
LC_SEGMENT_SPLIT_INFO in libSystem. ls stops at the same command in
libutil1.0. No guest success is claimed.
