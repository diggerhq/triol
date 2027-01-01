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
change the frozen #430 archive. The test checks that all 27 import addresses
are distinct, verifies branch destinations and refusal sequences in the
linked Mach-O, links an address consumer, hides three providers individually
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

With LLVM 21 here, the expanded provider digest was
20a0d01afbc24e264d2ccfe1d1f89908eeb026703ac26298a9ced5cb3be61790 and
the experimental closure digest was
4a3e978a6f5efef9b039789089918a6d07a0975d45eda533ed41da8ba8c4a197.
Using #504 85a26d09 tstart --aliases and the original 16 MiB spacing,
echo, jq and cat advance to an empty bind stream in libsystem_featureflags.
ls stops at a TLV export in ncurses. No guest success is claimed.
