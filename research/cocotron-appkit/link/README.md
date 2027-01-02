# ARM64 AppKit export check for Ghostty

Follow the [combined AppKit relink](appkit.md) and [Swift overlay](overlay/README.md)
to check Ghostty’s separate framework and Swift dependencies.
See the [HIToolbox experiment](hitoolbox.md) for event dispatch and queue checks.

Research only. Both strict links fail. The subsequent diagnostic links use
`-undefined dynamic_lookup` to inspect exports despite missing dependencies.
Keep these images out of the guest store. No API behaviour, process startup
or GUI has been tested. The original compile measurement stays unchanged.

Run from `research/cocotron-appkit` with Python 3, Git, Clang, ld64.lld and
LLVM tools 21.1.8. Use the directories containing `fontconfig/fontconfig.h`
(Fontconfig 2.18.4) and `ft2build.h` (FreeType 2.15.0). These are compile
headers only. CoreSVG comes from the pinned Darling tree. Use the verified
Ghostty archive cache from `../../integration/ghostty/check.sh --download`
or append `--thin /path/to/ghostty-arm64` for an already extracted slice.
Both routes check the same SHA-256.

```sh
scratch=$(mktemp -d)
sh tools/fetch.sh "$scratch/src"
python3 -IB link/check.py "$scratch/src" "$scratch/work" \
  "$FONTCONFIG_INCLUDE" "$FREETYPE_INCLUDE" --jobs 8
```

Use fresh scratch outside the checkout. Keep the mixed-license sources,
objects, images and extracted application there. Each build checks the
source revisions and needs a new work directory. The diagnostic uses the
412 successful units in the original table, omits five upstream stub,
forwarding and placeholder units listed in `EXCLUDE`, then adds four font
and three image units. UIFoundation contains just the pinned
`NSTextAttributeKeys.m`. AppKit re-exports it via LC_REEXPORT_DYLIB.

Two different absolute source and work roots produced identical images with
the versions above. Both compile paths map the resolved source prefix to
`/tirol-src` so file names in diagnostics are independent of scratch paths.

| Image | SHA-256 | Direct exports | Unresolved flat imports |
|---|---|---:|---:|
| AppKit | `5a6cfeb3eb7e02ba9635fb527324789a5dae14388261457b6dc1b7d6dd3f59d8` | 5444 | 1060 |
| UIFoundation | `4b9bd191b5d73dea231759971cd01b550af06bc005485a37295d4d9b3e41fb03` | 97 | 6 |

The checker compares Ghostty's chained imports at ordinal 8 to direct trie
exports and the actual re-export command. AppKit supplies 84 required names.
UIFoundation supplies `_NSFontAttributeName` and `_NSForegroundColorAttributeName`.
All six weak names are absent. For example, the exported
`_NSAccessibilityPostNotification` still needs the unresolved
`_NSAccessibilityPostNotificationWithUserInfo`. See each image's `.flat`
file for the complete missing list and `.errors` for strict linker diagnostics.

The original NSApplication object must import `___NSInitializeProcess`
(C name `__NSInitializeProcess`) as a control. The link uses NSApplication
rebuilt with `-DDARLING` and no shim. Neither image may import or define the
hook. Foundation build `463a5f7c` already registers it as constructor four
of five (slot 0x1aa360, target 0xc7b64). The routine handles logging.
NSProcessInfo reads arguments via `_NSGetArgc` and `_NSGetArgv`. A strict
build still needs a real Foundation dependency and guest verification of
constructor execution.

## Strict text dependency experiment

Run `link/strict.py` independently of the AppKit diagnostic. It builds a
CoreText constants library and nine UIFoundation units including the two
text keys required by Ghostty. This is a partial implementation. For example,
the upstream text block drawing and non-keyed paragraph encoding paths
still contain unimplemented methods. The check measures linking only.

Use the same pinned source tree and LLVM tools as above. Stage a scratch
root from [I02](../../darling-userland/README.md) ARM64 libraries. Set
`external` to the absolute build path ending in `src/external` and
`system` to the absolute directory containing the staged ARM64 libSystem
re-exports at their `/usr/lib/system` names. Use the same source-built
stack throughout. No Apple SDK or AppKit diagnostic image is needed.

```sh
sdk="$scratch/sdk"
fw="$sdk/System/Library/Frameworks"
mkdir -p "$sdk/usr/lib" "$fw/Foundation.framework/Versions/C" \
  "$fw/CoreFoundation.framework/Versions/A"
ln -s "$external/objc4/runtime/libobjc.A.dylib" "$sdk/usr/lib/libobjc.A.dylib"
ln -s "$external/libsystem/libSystem.B.dylib" "$sdk/usr/lib/libSystem.B.dylib"
ln -s "$system" "$sdk/usr/lib/system"
ln -s "$external/foundation/Foundation_arm64" "$fw/Foundation.framework/Versions/C/Foundation"
ln -s "$external/corefoundation/CoreFoundation_arm64" "$fw/CoreFoundation.framework/Versions/A/CoreFoundation"
python3 -IB link/strict.py "$scratch/src" "$scratch/text" "$sdk"
```

Use a fresh output directory. The linker needs CoreFoundation under its
install name to follow Foundation's re-export. The script disables default
search paths, requires strict resolution, checks both install names and
decodes chained imports. CoreText must bind its constant string class to
CoreFoundation. UIFoundation must export both text keys and bind the tracking
key to CoreText. No weak imports or special ordinals are accepted. Run
`sh check.sh` for offline rejection controls.

The measured provider SHA-256 prefixes are `463a5f7c` (Foundation),
`d16cf949` (CoreFoundation), `86d1d523` (libobjc) and `07ec9871` (libSystem).
The linker warns about dependencies targeting newer macOS versions, including
kernel 14 and dyld 26.4. A successful link does not establish deployment
compatibility or guest execution. Keep all build products outside Git.

See [CoreText font and shaping coverage](fonts.md) for the expanded host diagnostic.

[Check Onyx2D bindings](onyx.md) after building both graphics and text diagnostics.

[Font engines](engines.md) checks HarfBuzz and FreeType bindings in the Onyx2D and CoreText diagnostics.

[Fontconfig bindings for Onyx2D](fontconfig.md) extend the FreeType experiment.

[Native image codec check](jpeg.md) checks the ARM64 JPEG, PNG, GIF and zlib bindings.

## Reproduce the full L04 input for the reduced AppKit host link

Run from the repository root on Linux with Bash, GNU tools, Python 3 and
unwrapped LLVM 21.1.8. The script reads pinned commits from the local Git
object database. In a fresh clone of diggerhq/triol, fetch the additional
PR histories if missing.

    git fetch origin refs/pull/372/head refs/pull/428/head refs/pull/509/head
    out=$(mktemp -d)/l04
    bash research/cocotron-appkit/link/l04.sh "$out"

Use `$out/obj/full615.dylib`. The script verifies the export count (957)
and SHA-256 of this final image. The intermediate `obj/libsystem_kernel.dylib`
already includes the public wrappers from #372 and exports 904 symbols.
The standalone #615 build exports 804. Both lack symbols needed by other frameworks.

The build starts at #615 on main. In scratch it adds public wrappers from
#372, compatibility code from #428 and closure helpers from #509. The
voucher and reply-port definitions already in mach_msg.c take precedence.
The CPU query fallback accepts only the fixed-register call with a CPU
output pointer on a single-CPU commpage. It assumes a writable output
pointer. Other forms follow the existing refusal path.

This reproduces one research input, including its unsupported operations.
It does not install the image or exercise any syscall. The image targets
macOS 14 and may cause a deployment-version warning when linking for 11.

The same script uses a host C compiler (`cc`) and builds a separate
`$out/obj/layout.dylib` with one more export, `_posix_spawnattr_setpgroup`,
requested by Foundation. It checks the 958 names and the image hash.
This helper accepts the opaque handles from the pinned L04 spawn wrapper.
The host test checks both null cases and compares every descriptor byte
after three updates. The setter alone does not enable SETPGROUP or spawn
a child.

ABI facts for this original helper come from Darling 2e20fd3d's XNU
`bsd/sys/spawn_internal.h` and `libsyscall/wrappers/spawn/posix_spawn.c`.
The 32-bit group starts at offset 12 after two shorts and two signal sets.
A missing handle returns EINVAL. No XNU source is built or included.

The optional research image `$out/obj/reply.dylib` adds four
exports to the preceding layout probe (962 total). The host checks use
original wire vectors. They do not execute the kernel or a framework.

- Foundation weakly imports `posix_spawn_file_actions_addchdir_np`.
  The helper encodes action 5 with a NUL-terminated path at offset 8 in
  the existing 1040-byte record. The host test reuses #372's allocator
  controls and checks growth, allocation failure and the 1024-byte limit.
  This only queues an action. Child directory changes are unverified.
- IOKit's `mig_reply_setup` prepares a 36-byte MIG error reply using
  L04's NDR record. The caller supplies the return code and voucher.
- libbsm's legacy `getaudit` uses the existing `getaudit_addr` wrapper
  (BSD 357) and projects the first terminal address word. Its host test
  injects a record and a failure. Guest syscall support remains unverified.
- MobileGestalt's private `__darling_get_platform_identity` returns EIO
  without writing an identity because Tirol has no Darling server cache.
  Device identification remains unavailable. Keep this compatibility
  refusal confined to the host probe.

Interface facts are from Darling 2e20fd3d under `src/external/xnu`,
specifically `osfmk/mach/message.h`, `libsyscall/mach/mig_reply_setup.c`,
`bsd/bsm/audit.h`, `libsyscall/wrappers/legacy/getaudit.c` and Darling's
`linux_premigration/ext/for-platform-identity.c`. No upstream code is
compiled into these helpers.

### Bounded Darling sleep

The same Linux host build also writes `$out/obj/sleep.dylib`. The
pinned `reply.dylib` remains unchanged. Only the new image uses
`DROP_SLEEP` in the pinned compatibility assembly to omit refusal 60002.
It links the original C implementation in `nanosleep.c` and checks the
same 962 exports. Use it with C05_WORKER and Mach wait-until support.

Darling 2e20fd3d, `src/external/libc/gen/nanosleep.c` and XNU's
`darling/src/libsystem_kernel/emulation/include/linux_premigration/ext/darling-nanosleep.h`
supply the ABI. The caller passes a cancellation flag, signed 64-bit
seconds and signed 32-bit nanoseconds. It handles the initial cancellation
check, errno and remaining time. The helper returns zero or a positive
Darwin errno. Cancellation delivery while asleep remains unsupported.

The wrapper uses the K10 timebase (-89) and absolute counter (-3) to
compute a checked deadline rounded up to whole ticks for mach_wait_until
(-90). Invalid input, overflow and rejected deadlines return EINVAL.
KERN_ABORTED maps to EINTR and other Mach failures to EIO. The worker
scheduler at 735f88d5 rejects waits over one second into the future.
The host test covers conversion, overflow and status translation.

On QEMU virt with CPU max at 735f88d5, both signed CoreVideo client
layouts (b2c266d8) hit BRK 0x4c04 with reply.dylib. With sleep.dylib
the measured timebase was 1/1 at 1 GHz. In a separate trace both
layouts resumed after four 10 ms deadlines and observed three callbacks
with the failure flag clear. The lifecycle remains incomplete. Darwin
psynch_cvwait, psynch_mutexwait and psynch_mutexdrop returned ENOSYS.
The uninstrumented runs hit a pthread wake trap or the 18 s host bound.

### Public semaphore timeout

The L04 build also produces `obj/timed.dylib` with the same 962 exports
as `reply.dylib`. The public arm64 caller passes the two 32-bit fields of
mach_timespec_t together in x1. The raw -38 trap takes w1 seconds and w2
nanoseconds. The variant unpacks only the public wrapper. The raw trap,
the four previous dylibs and their pins remain unchanged.

Use the L04 build above. Set START to an absolute runtime/start path at
#752 commit 98248db8 in a separate checkout, with C05 dependencies installed.

    (cd "$START" && bash check.sh)
    python3 -IB research/cocotron-appkit/link/timedwait.py "$START" "$out/obj" "$START/target/c05-run/build/kernel.elf"

The same signed caller leaves 13 in w2. The original image returns 11
from the client because invalid nanoseconds consumed a permit. The new
one rejects the interval with KERN_INVALID_VALUE (18), preserves the permit, checks a zero poll and
a refusal one nanosecond past five seconds, and waits at least five milliseconds on an empty
semaphore. Both layouts must exit 37 with the new provider. This tests
the wrapper only. It does not exercise delayed Dispatch callbacks.

The register packing follows a local ARM64 Dispatch trace and the public
interfaces in apple-oss-distributions/xnu xnu-12377.121.6 (APSL-2.0),
osfmk/mach/semaphore.h (SHA-256 7fed6106a3e3a677a617b1e2e35f083b97d3067b8c80146aa3e5d83bdc41190d),
clock_types.h and mach_traps.h (digests in runtime/start/PROVENANCE.json
at #752). Original implementation and tests. No upstream code copied.
