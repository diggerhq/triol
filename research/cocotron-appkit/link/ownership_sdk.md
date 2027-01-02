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

For a dynamic binding control, use the entry_owner client from 88258583:

```sh
git fetch origin 88258583bf7ba97e7cc50fad01a122762154df75
git show 88258583:runtime/start/harness/entry_owner/client.c > "$OUT/client.c"
clang -DL04 -ffreestanding -fno-stack-protector -O2 --target=arm64-apple-macos14 \
  -c "$OUT/client.c" -o "$OUT/client.o"
ld64.lld -arch arm64 -platform_version macos 14 27 -Z -syslibroot "$SDK" \
  -ignore_auto_link -fixup_chains -no_uuid -adhoc_codesign -undefined error \
  --error-limit=0 -pagezero_size 0x4000 "$OUT/client.o" -L/usr/lib -lSystem -o "$OUT/client"
llvm-nm -m "$OUT/client" | grep '_mach_memory_entry_ownership (from libSystem)'
```

The same link with the combined timing image alone fails only on
_mach_memory_entry_ownership. Both links warn about libdyld's newer
minimum version. All imports in the successful client bind to libSystem.

## Signed dynamic replay

Build the base C05 kernel at 88258583 with and without C05_ENTRY_OWNER=1.
Use the ui_draw slides with the Foundation closure and 754e1ec5 kernel
library. Reuse the same signed launch and RAM inputs across the two
kernels for each slide. The revised probe uses message 3223 to compare
task send references before and after both ownership rounds, accounting
for references acquired before main.

| Case | Both slides | EL0 / EL1 traps |
| --- | --- | --- |
| Enabled | entry passed, exit 37 | 122 / 0 |
| Stock | allocation rejected, exit 46 | 82 / 0 |
| Enabled, recompile with -DLEAK_COPY | reference mismatch, exit 91 | 119 / 0 |

The client SHA256 was
`a9305824f5fc1d9a32387c5c01795a77321c58cbbf31224a4c4c889077b13a5e`.
The leak control adds a task reference and must fail before printing success.

Strict WebCore replay with the same 1,113 objects and #791 provider lost only
mach_memory_entry_ownership. IOSurfaceSetOwnershipIdentity and the
NSAccessibilityRemoteUIElement class remain unresolved. The one-task test does
not exercise IOSurface accounting or cross-task ownership.
