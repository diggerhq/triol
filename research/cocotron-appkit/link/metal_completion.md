# Immediate CPU drawable completion

This separate host build leaves the default Metal recipe unchanged. It
uses the pinned Darling Metal source (2cf8e37c, MPL-2.0) and its Indium
gitlink (27ca5c6c). Only a scratch copy of MTLCommandBuffer.mm changes
between the baseline and completion links. Keep generated sources and
images in scratch.

## Contract

A CPU drawable implements `- (void)_tirolPresentAfterCompletion:(BOOL)success`.
Only immediate `presentDrawable:` takes this branch, after the original nil
and committed checks and all three Indium bridge selectors. Timed requests
and ordinary drawables keep their original scheduled behavior.

The completion handler retains the drawable across autorelease drains and
releases it when the handler is destroyed, including when discarded before
submission. The handler captures neither the queue nor its command buffer.
It finishes pending IOSurface bookkeeping and reports YES only for an
Indium private buffer without a recorded error. Missing native state,
cancellation and submission or export errors report NO. A successful
command can still drop a frame in QuartzCore. Observe the presented
handler and its timestamp. Indium can wake waitUntilCompleted before
running completion handlers.

## Reproduce

From research/cocotron-appkit, use the trees from [Indium](indium.md) and
[enabled Metal](metal_device.md), unwrapped LLVM 21.1.8 with development
headers, CMake and the unchanged pinned Ghostty arm64 slice. The .inputs
files must still point to their objects. Only .o files are consumed from
them. SDK is a separate signed guest root with Foundation, CoreFoundation,
libobjc, libSystem, libc++, libc++abi, IOKit, corrected IOSurface (0012f630)
and CoreGraphics at their install names. Use a fresh output directory.

```sh
python3 -IB link/metal_completion.py "$scratch/src" "$scratch/metal" \
  "$scratch/vk" "$scratch/metal-device" "$scratch/indium-link" \
  "$SDK" "$thin" "$scratch/completion"
```

The script rebuilds Iridium with its translator ID and compiles the two
dynamic loaders on their guest dyld branches. It verifies the 134-object
baseline (5469dcdb), then replaces only the command-buffer unit. Both
strict links record their linker commands. The resulting Metal (29d060c0)
has the same 6,832 exports and 4,734 chained import records, including
4,389 coalescing lookups. Seven of those names come from libc++abi.
No flat lookup or weak import is allowed. The selector must be absent
from baseline and present in the opt-in build.

Run the ownership and dispatch controls with GNUstep Base and libobjc2
on a native host. Use a C++17 compiler with the GNUstep headers and
libraries on its search paths.

```sh
clang++ -std=c++17 -fobjc-runtime=gnustep-2.0 -fblocks \
  link/metal_completion_test.mm -lgnustep-base -lobjc -o "$scratch/receipt"
"$scratch/receipt"
```

The controls cover ordinary, nil and timed requests, retention through a
pool drain, success, error, missing native state and discarded handlers.
They do not create a device or run GPU work. The guest still lacks the
Mach-O Vulkan, LLVM and mslc libraries. LLD also warns that libsystem_kernel
and libdyld target newer macOS versions than the 11.0 link target.
