# Four Ghostty file imports

Use an existing #806 ownership_sdk.sh output with SHA-256 prefix 754e1ec5
and unwrapped LLVM 21.1.8 for cross-compilation. No full SDK build is needed.
Run from the repository root with a fresh scratch directory.

```bash
set -eu
here=research/cocotron-appkit/link/ghostty_files
work=$(mktemp -d)
bash "$here/build.sh" "$OUT806" "$work/files"
python3 -IB "$here/check.py" "$OUT806" "$work/files" "$work/run"
sh kernel/vfs/check.sh
```

The first command using build.sh checks the original digest, tests the
spawn action allocator and rebuilds only the MIG and public wrapper unit.
It reuses the other #806 objects. The result has 967 exports, SHA-256
`3b447f0d3673257e00cb75cc2ce3c0e84f95e937b79909ffcd57c2f5442f7888`.
The two-argument build stays independent of #839.

## Combined WebKit and Ghostty image

Run from the #854 repository root. Fetch the pinned #839 commit once if
absent. Use the same existing #806 output and LLVM 21.1.8 as above.

```bash
git fetch origin 5a6c650bac5c2100a0deb4bc6b7f5607545420b0
bash research/cocotron-appkit/link/ghostty_files/build.sh "$OUT806" "$NEW" --with-guards
```

Use `$NEW/libsystem_kernel.dylib` as the single kernel library in the
overlay below. Its SHA-256 is
`421e58b3ea367594e6bd7e9871840ebb1c8a8046a07f61c3a1fa83a2ff7a5d52`.
The 969 exports retain mach_port_unguard from #806 and add mach_port_guard
and mach_voucher_deallocate from #839 alongside the four file APIs.
The library requires the #839 guest guard enforcement and #854 Unix file
handlers for the tested behavior.

For regression coverage run from a committed #854 checkout:

```bash
bash research/cocotron-appkit/link/ghostty_files/check_combined.sh "$OUT806" "$work/regression"
```

This compares the combined exports with the union of both standalone
builds and checks the original file image digest. It overlays the pinned
#839 guard implementation on an isolated archive of #854 for both signed
guest clients. The two runs must produce identical kernel binaries.
No source checkout or SDK is modified.

## SDK replay

In a fresh SDK overlay use files/libsystem_kernel.dylib at
usr/lib/system/libsystem_kernel.dylib without writing through a symlink.
Keep usr/lib/libSystem.B.dylib (07ec9871) unchanged. To check reexports
from the SDK owner's tree after running check.py:

```bash
ld64.lld -arch arm64 -platform_version macos 14 27 -Z -syslibroot "$SDK" \
    -ignore_auto_link -fixup_chains -no_uuid -adhoc_codesign -undefined error \
    --error-limit=0 -pagezero_size 0x4000 "$work/run/client.o" -L/usr/lib -lSystem -o "$work/sdk-client"
llvm-nm -m "$work/sdk-client" | grep -E '_(futimens|renameat|renameatx_np|posix_spawn_file_actions_addfchdir_np) \(from libSystem\)'
```

The standalone test uses the signed kernel dylib directly alongside C04.
The original #806 image fails the same client link on exactly four names.
Both QEMU layouts exited 37 with 33 EL0 traps and zero EL1 traps each.
The umbrella and Ghostty executable require separate replay.

## Audit and limits

Original Apache-2.0 code. Public interface facts from the pinned L04
inventory and darlinghq/darling-xnu 45136fd1 (APSL-2.0, per-file terms
apply), bsd/sys/{spawn_internal,syslimits,stat,stdio}.h, libsyscall
CMakeLists.txt and wrapper interfaces. No external code included.
Darling-Libc e3e74289 and the #229 ABI report did not provide the missing
file wrappers. The XNU libsyscall build lists the corresponding source
units. L04 uses independent implementations.

- renameat and renameatx_np reuse the private #806 traps 465 and 488.
  C05 Unix resolves both directory descriptors through the guest table,
  supports replacement and RENAME_EXCL, and rejects other flags with
  ENOTSUP. Failed copyin and EXCL collisions leave both names intact.
- futimens uses fsetattrlist (229) with only access and modification
  attributes. Explicit times retain nanoseconds. UTIME_NOW and null use
  one guest wall clock reading at microsecond precision. UTIME_OMIT
  preserves the prior value. F01 keeps its logical clock for change time.
- posix_spawn_file_actions_addfchdir_np encodes PSFA_FCHDIR through the
  existing append_action allocator. The guest checks the action bytes.
  The host checks growth, failure atomicity, invalid descriptors and errno.
  Child execution of this action is outside the probe.
- exc_server requires a MIG server from mach/exc.defs and the exception
  catchers. The #806 client generator supplies no such server. This
  image leaves that import unresolved.
