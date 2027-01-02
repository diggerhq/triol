# L04 memory entry client

Use LLVM 21.1.8 and the archived inputs of l04.sh. Fetch the two additional
revisions if absent, then run from the repository root with a new absolute OUT.

```sh
git fetch origin 45040089efe762f41f542960ebecb73e3511814e
git fetch origin fe3f3748a11626ccb31a5bbc39399d17de40b3fc
bash research/cocotron-appkit/link/ownership_sdk.sh "$OUT"
```

The script verifies the original 962-export combined image under base/obj,
regenerates MIG from the 4902 facts in a separate directory, checks unchanged
trap assembly and verifies exactly one additional public symbol. In a fresh
SDK overlay use OUT/libsystem_kernel.dylib as usr/lib/system/libsystem_kernel.dylib.
Keep every other input including libSystem.B.dylib (07ec9871) unchanged.
Avoid writing through symlinks. The umbrella already reexports this install name.

For a dynamic binding control, use the entry_owner client from 120ee658:

```sh
git show 120ee658:runtime/start/harness/entry_owner/client.c > "$OUT/client.c"
clang -DL04 -ffreestanding -fno-stack-protector -O2 --target=arm64-apple-macos14 \
  -c "$OUT/client.c" -o "$OUT/client.o"
ld64.lld -arch arm64 -platform_version macos 14 27 -Z -syslibroot "$SDK" \
  -ignore_auto_link -fixup_chains -no_uuid -adhoc_codesign -undefined error \
  --error-limit=0 -pagezero_size 0x4000 "$OUT/client.o" -L/usr/lib -lSystem -o "$OUT/client"
llvm-nm -m "$OUT/client" | grep '_mach_memory_entry_ownership (from libSystem)'
```

The same link with the combined timing image alone fails only on
_mach_memory_entry_ownership. Both signed slides of 04050f7b exit 46 on
stock. With C05_ENTRY_OWNER=1 at 120ee658 both reach client.c line 116
and exit 216. The static probe assumes one task reference. The dynamic
trace has two task_self calls before main and a third in main. Separate
diagnostics counted three references at startup and after both rounds.

Strict WebCore replay with the same 1,113 objects and #791 provider lost only
mach_memory_entry_ownership. IOSurfaceSetOwnershipIdentity and the
NSAccessibilityRemoteUIElement class remain unresolved. This is client
link evidence only. The one-task server and IOSurface accounting require
separate validation.
