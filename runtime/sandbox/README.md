# WebKit sandbox imports

Run `./check.sh` on Linux with Clang, LLD, llvm-nm and llvm-objdump.
The host test checks copied key/value ownership, profile lifetime and 13
terminal cases in child processes. The arm64 Mach-O link uses a test-only
libSystem export list. It checks the client's undefined names against
`imports.txt` and checks the provider for the unsupported trap. No guest,
WebKit build or real sandboxed launch is covered.

For SDK integration compile `sandbox.c` with the client's Darwin target,
`-O2 -ffreestanding -fno-stack-protector`. Link the object directly or use
the dylib command in check.sh with the real Tirol libSystem provider.
The install name is /usr/lib/libsandbox.1.dylib. Keep this header separate
from WebKit's own declarations.

## Limits

Only (version 1) followed by (deny default) is accepted, up to 4096 bytes.
No variables or extensions are interpreted. Parameters are owned by the
handle and unused by this unconditional policy. The one-byte deny record
is local to this provider. Never interchange caches with another runtime.
Only free profiles returned by the compiler. Callers serialize handle access.

WebKit can retry a failed compilation through sandbox_init_with_parameters
and can pass a stack profile reconstructed from cache directly to apply.
Unsupported compilation and **all** applications stop execution at the
Tirol unsupported trap (arm64 BRK 0x4c05 with x16 = 0x5342). No policy is
installed. Even applying deny.sb stops. K09 needs a kernel policy installer
and syscall enforcement before any success path can be enabled. The separate
slow initializer is addressed below.

Interface facts and caller behavior inspected in public WebKit at
3f81d03942d00c1248d8bf2b34cdecca47a0c171 (BSD notices in source files)
- [SandboxSPI.h](https://github.com/WebKit/WebKit/blob/3f81d03942d00c1248d8bf2b34cdecca47a0c171/Source/WTF/wtf/spi/darwin/SandboxSPI.h)
- [AuxiliaryProcessMac.mm](https://github.com/WebKit/WebKit/blob/3f81d03942d00c1248d8bf2b34cdecca47a0c171/Source/WebKit/Shared/mac/AuxiliaryProcessMac.mm)

## Slow initializer in libsystem_sandbox

This is a separate source-only change for the provider reexported by
libSystem. The seven imports above cannot intercept it. The recipe changes
only the body of sandbox_init_with_parameters. Any profile, flags or
parameter list yields -1 and ENOTSUP. An optional diagnostic is allocated
for sandbox_free_error. Allocation failure yields -1, NULL and ENOMEM.
No applied marker is recorded. Other APIs, including sandbox_init and
sandbox_init_with_extensions, retain their stock behavior and remain
unsuitable for policy enforcement. Do not launch helpers.

Run from runtime/sandbox with local, unmodified sources. D is
[Darling 2e20fd3d](https://github.com/darlinghq/darling/blob/2e20fd3dfb6c93ffa52a38288c779be77bd256a0/src/sandbox/sandbox.c#L322-L330).
W is [darling-webkit 30ac25c3](https://github.com/darlinghq/darling-webkit/blob/30ac25c3dc8b3ddf0b06ae46f83d0097aa4becb1/Source/WebKit/Shared/mac/AuxiliaryProcessMac.mm#L543-L558).

```sh
python3 -B source-check.py "$D/src/sandbox/sandbox.c" \
  "$W/Source/WebKit/Shared/mac/AuxiliaryProcessMac.mm" \
  "$W/Source/WebKit/Shared/AuxiliaryProcess.cpp"
```

The host test verifies all three source hashes, extracts the stock and fixed
initializer and free routine, and runs the pinned fallback, failure guard
and startup statements with test adapters. An unavailable cache directory
forces the slow path. The stock control sets the marker and reaches the
continuation sentinel. The fixed version aborts via the caller's CRASH
branch before initializeProcess and client IPC (AuxiliaryProcess.cpp:101–120).
This is a branch test with simulated dependencies, not a WebKit execution.

### Scratch SDK replay

Use a **disposable**, independently configured ARM64 Darling Ninja tree
matching the #806 SDK build. Use its original compiler environment. SCRATCH
must contain darling (source) and build (configured there, with dependencies
already built). Do not point this at the installed SDK, a shared build,
or a copied cache with absolute paths to another tree. WEBKIT_IMAGE and
LIBSYSTEM are the local thin ARM64 WebKit and libSystem.B.dylib images.

```sh
./rebuild.sh "$SCRATCH" "$WEBKIT_IMAGE" "$LIBSYSTEM"
```

The script saves the Ninja command graph, exact compile lines, verbose logs,
stock and candidate images in a new sandbox-review directory. It rebuilds
the final target, not firstpass, using the same flags and post-link rules
twice. Stock must reproduce aad0700d before the replacement is built.
Only the disposable source is restored on exit. Discard the build tree
after comparison. Nothing is installed. For other existing build layouts,
use the identical final target in a disposable tree and the individual steps

```sh
ninja -C "$BUILD" -t commands src/sandbox/libsystem_sandbox.dylib > "$OUT/commands.txt"
python3 -B fix.py "$D/src/sandbox/sandbox.c" "$OUT/fixed.c"
# Compile fixed.c in place of sandbox.c in the scratch replay, preserving the
# source directory's quoted include search and the final link/sign commands.
python3 -B sdk.py "$WEBKIT_IMAGE" "$LIBSYSTEM" "$STOCK" --replacement "$CANDIDATE"
```

Omit --replacement to check the stock route alone. sdk.py checks the reported
WebKit SHA-256 prefix 7384a7c3, full #806 hashes for libSystem and the stock
provider, the seven strong imports at ordinal 3, the strong initializer at
45, the [libSystem reexport](https://github.com/darlinghq/darling-Libsystem/blob/1b0507057a4d0fc820a55be0f2274589aa67be22/CMakeLists.txt#L71-L87)
and its stock export at +0x788c. The replacement check compares install name,
export inventory and presence of the diagnostic. These static checks do
not prove runtime behavior. Keep scratch inputs and products local under
the original sources' licensing terms.
