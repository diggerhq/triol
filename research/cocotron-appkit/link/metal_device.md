# ARM64 Metal device imports

Use the scratch tree from [Indium](indium.md), including the original
QuartzCore inputs. Initialize darling-metal's deps/mslc at its gitlink
(darlinghq/mslc 6873cd0b, MIT). Only the header is used. With unwrapped
LLVM 21.1.8 on PATH, run from research/cocotron-appkit.

```sh
python3 -IB link/metal_device.py "$scratch/src" "$scratch/metal" \
  "$scratch/vk" "$scratch/indium-link" "$thin" "$scratch/metal-device"
```

The probe compiles all 79 distinct Objective-C++ Metal units from
darlinghq/darling-metal 2cf8e37c (MPL-2.0) with DARLING_METAL_ENABLED.
The isolated Metal image exports 1,220 names, satisfies all seven required
Ghostty ordinal 19 imports and binds 26 names to Indium. Removing
MTLDevice.mm loses MTLCopyAllDevices and MTLCreateSystemDefaultDevice.
QuartzCore keeps all 1,164 exports and drops from 404 to 402 isolated
flat imports by binding MTLCreateSystemDefaultDevice and the
MTLResidencySetDescriptor class to Metal.

Strict linking still fails. Metal has 269 flat imports including IOKit
registry calls and private IOSurface GPU callbacks. Source compilation
also loads /usr/lib/darling/libmslc.dylib at runtime. Indium still needs
Vulkan and shader translation. These host diagnostics stay in scratch.
No guest device creation, command execution or presentation is tested.
