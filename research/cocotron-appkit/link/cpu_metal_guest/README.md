# Independent CPU presentation probes

Run from research/cocotron-appkit with unwrapped LLVM 21.1.8, the pinned
source checkout used by cpu_metal.py (including darling-metal 2cf8e37c),
and a fresh output path. Use the retained SDK with Metal 29d060c0,
QuartzCore 4ee7fb27 and IOSurface 71ad90cb. The script checks those SHA-256
prefixes, prints full direct input hashes, and requires strong two-level
client bindings. It builds only the clients.

```sh
python3 -IB link/cpu_metal_guest/build.py "$src" "$out" --sdk "$sdk"
```

Use `--compile-only` instead of `--sdk "$sdk"` for the object check.
The independent host pixel control needs only a C compiler.

```sh
cc -std=c11 -Wall -Wextra -Werror link/cpu_metal_guest/test.c -o /tmp/pixels
/tmp/pixels
```

Run `$out/surface` and `$out/metal` separately as main executables in the
usual signed guest replay on both slides, preserving the retained providers
and their dependency closure. Record the hashes after any guest signing,
stderr or write traps, exit status and first fault PC. Both clients expect
exit 0. A trap before the first marker needs loader or startup tracing.

## Independent dependency diagnostics

Add `--dependencies` to build `$out/metal-dependencies`. Boot it as the
main executable in a fresh guest for each slide, using the same closure
as `$out/metal`. The client retains the Metal probe's strong references
and load commands. It never calls the device factory or enumerator.
The object check compares control imports and the strict link checks
the library list and libSystem loader bindings. No LLVM or Vulkan load
command is added.

The client reports each absolute path to stderr, opens it with RTLD_LAZY,
and looks up its C symbol. It reads dlerror immediately after each loader
operation and prints failures before continuing. It closes each successful
open. The fixed-closure interpreter only sees images already staged at
the requested paths.

| Path | Test | Exit contribution |
| --- | --- | --- |
| /usr/lib/libLLVM-21.dylib | Call LLVMGetVersion and print the major | 1 open, 2 lookup, 3 wrong major, add 4 for close failure |
| /usr/lib/libvulkan.1.dylib | Resolve vkGetInstanceProcAddr | 16 open, 32 lookup, add 64 for close failure |

Add both contributions. Exit 0 means both checks succeeded. Exit 17
means both opens failed. No Vulkan instance, device or GPU work is
requested. Host controls use real shared libraries, including an LLVM
version other than 21.

```sh
python3 -IB link/cpu_metal_guest/test_dependencies.py "$LLVM21" "$LLVM_OTHER" "$VULKAN"
```

## Optional device inventory

Add `--enumerate-devices` to either build mode to produce a third client,
`$out/metal-enumerate`. Run it in its own signed guest with the same inputs.
Only this client imports MTLCopyAllDevices. It releases the copied array
before the original default-device test, including on exception. No listed
device is substituted for the default.

| Stage | stderr |
| --- | --- |
| 6 | enumerate |
| 7 | devices nil |
| 8 | device count, then an unsigned decimal count on the next line |
| 9 | headless yes or headless no for each array element |

These markers precede stage 10. A nil array and a nonnil empty array are
distinct observations. Both continue to the factory. An Objective-C
exception returns the current stage.

The SDK team's earlier signed enumeration experiment (273a804c with #884)
reported an Iridium LLVM 21 error on both slides, a nonnil array of zero
devices, then nil from the factory and exit 11. Neither run reached a
drawable. That result predates this opt-in build.

## Metal

The last stderr marker identifies the operation entered. The tens digit
identifies its stage. An Objective-C exception returns the stage number
itself. The factory has no NSError parameter. A process abort, C++ failure
or guest fault can prevent any exit code.

| Marker | Nonzero results |
| --- | --- |
| device | 10 exception, 11 nil factory result |
| drawable | 20 exception, 21 layer allocation, 22 drawable without device, 23 nil drawable, 24 texture identity or shape |
| shared write | 30 exception, 31 backing or sharing, 32 stride, 33 CPU write or read |
| present | 40 exception, 41 premature contents or time, 42 no image, 43 missing timestamp |
| snapshot | 50 exception, 51 image format or shape, 52 no provider, 53 no data, 54 pixel or length mismatch |
| snapshot verified | All six pixels matched before teardown |

The client writes directly to the texture's shared buffer, presents only
after CPU writes finish, then clears the source before reading the retained
CGImage. The oracle checks every visible byte including alpha in native
row order. Padding is excluded. No command queue, shader, GPU submission,
window server or display scanout is tested. A missing device leaves all
later Metal stages untested. There is no replacement device.

## IOSurface

The layer in ../cpu_metal.m uses a shared MTLBuffer. A separate IOSurface
control runs even when the device is unavailable. It checks creation (71),
geometry (72), write lock (73), write and unlock (74), read-only lock (75)
and exact readback and unlock (76). It proves only local CPU storage.

Original test code using the public interfaces from Darling Metal (MPL-2.0),
Cocotron QuartzCore and Darling IOSurface (GPL-3.0-or-later headers), and
the local CPU provider contracts in ../cpu_metal.md and ../surface.md.
