# MetalKit view link probe

From research/cocotron-appkit with the pinned sources, LLVM 21.1.8 and
the unchanged ARM64 Ghostty slice, use a fresh output directory.

    python3 -IB link/metalkit.py SRC OUT THIN --compile-only

The source tree must include Darling's pinned src/external/metal
submodule. The probe compiles its MPL-2.0 MTKView.m with Metal enabled.
It verifies the exact class and metaclass demand at ordinal 20 and the
same two references from a separate subclass. The provider-free link
fails on 23 symbols here, including NSView, CAMetalLayer and three Metal
descriptor classes. This control distinguishes the enabled implementation
from a class declaration alone.

Replace --compile-only with --sdk ROOT to attempt strict framework and
client links against a separate ARM64 system tree. The CPU-only QuartzCore
build lacks CAMetalLayer. A successful link requires that class, the
Metal descriptors and Foundation's _NSWeakRef, among other dependencies.
The script requires strong chained bindings and limits MetalKit exports
to the two names imported by Ghostty. It does not install either output.

The standalone client requests a paused view with no device and checks
its layer and preferred frame rate. Exit 37 would indicate success.
The compile check does not run it or demonstrate drawable presentation.
