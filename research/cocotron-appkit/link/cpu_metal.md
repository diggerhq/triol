# Shared-buffer CAMetalLayer experiment

Run from research/cocotron-appkit with the pinned sources used by cpu_quartz.py.

    cc -Wall -Wextra -Werror link/cpu_metal_test.c -o /tmp/rows && /tmp/rows
    python3 -IB link/cpu_metal.py SRC FRESH
    python3 -IB link/cpu_metal.py SRC FRESH2 --combined BASE --sdk SDK --providers PROVIDERS...

Use the same combined object root and ordered providers as cpu_quartz_strict.py,
adding full Metal. The strict run checks the original 630 exports first, then
requires the layer class and metaclass, all old exports and direct bindings.
The default run only compiles objects. Neither mode installs them or runs a guest.

The original layer implementation uses the pinned Cocotron QuartzCore and
Darling Metal public declarations. A caller supplies a real device. The layer
requests a shared buffer and a 2D BGRA8 render target backed by that buffer.
Indium PrivateBuffer::newTexture can decline a layout. No device, unsupported
geometry, exhausted slots or a refused texture gives no drawable. The native
test covers stride and extent arithmetic only.

The intended command-buffer integration requires a Metal build calling
`-_tirolPresentAfterCompletion:` once with the completion success flag.
Stock Metal calls generic present at scheduling time, which is too early.
Do not use it to render with this profile. Direct present requires that
the caller has already completed all writes. A successful presentation
copies the buffer to an immutable device RGB image for CALayer.contents.
The CPU context still requires an explicit render. Callback time records
publication to the layer, without a physical refresh or scanout guarantee.

This experiment assumes serialized configuration and presentation, one
scale-one layer up to 800 by 600, premultiplied BGRA and immediate presentation.
Timed presentation raises an exception. No vsync, EDR, custom color spaces,
residency set, transaction presentation or waiting for a free drawable.
Slots return on drawable destruction. framebufferOnly restricts requested
texture usage but cannot enforce private storage on this shared path.
The profile has no guest device or pixel verification yet.

The shared notification code delivers registered handlers once, including
when a command fails or a snapshot is refused. Check presentedTime for zero
on a dropped frame. Handlers should use their drawable argument to avoid
a retain cycle if the caller abandons an unsubmitted drawable.

Run the notification test with GNUstep Base and libobjc2 on a native host.

    clang $(gnustep-config --objc-flags) -fobjc-runtime=gnustep-2.0 -fblocks \
        link/cpu_callbacks_test.m $(gnustep-config --base-libs) -o /tmp/notifications
    /tmp/notifications

This exercises two handlers, failed and successful completions, duplicate
delivery and reentrant delivery. It does not allocate a Metal resource.

The opt-in provider check permits ordinal -3 (weak lookup) in the input
Metal framework for locally exported definitions and seven C++ allocation
operators when Metal directly loads the SDK's ARM64 usr/lib/libc++abi.dylib and it exports
them. This checks the provider identity and requires linker-signed or ad hoc signature metadata.
With ldid on PATH, test_cpu_quartz_strict.py also signs an original
fixture ad hoc and checks it alongside linker-signed and unsigned cases.
Guest signature verification and actual load order remain separate checks.
Weak lookup is distinct from
flat lookup (-2). The CPU-only recipe keeps its previous checks. Generated
QuartzCore, MetalKit and client imports must all have positive ordinals
and no weak imports. The MetalKit link explicitly lists CoreFoundation
after Foundation to account for the SDK re-export in both outputs.
