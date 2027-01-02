# Headless CPU Vulkan instance probe

This independent C client checks the lookup contract in Darling Indium
27ca5c6c (dynamic-vk.cpp, indium.cpp and device.cpp). It enables
VK_KHR_surface on a Vulkan 1.3 instance and requires a variant-zero CPU
device with timeline semaphores. It additionally checks a combined
graphics/compute/transfer queue family and host-visible coherent memory.
It stops before logical device creation, shader compilation or presentation.
No Metal, LLVM or Vulkan load command is needed by the client.

Run from this directory on Linux with Git, GNU sed, Python 3, CMake 4.5,
Ninja 1.13 and unwrapped Clang/LLVM/lld 21.1.8. Use fresh scratch paths.

```sh
work=$(mktemp -d)
sw=$work/swiftshader
git init -q "$sw"
git -C "$sw" fetch --depth 1 https://github.com/google/swiftshader 8c473a111d30c193683b93600b6f571940800d08
git -C "$sw" checkout -q --detach FETCH_HEAD
# LOADER is an absolute libvulkan.so.1 path, LVP the matching Lavapipe ICD JSON.
./check.sh "$sw" "$LOADER" "$LVP" "$work/local"
```

Use a compiler and loader with compatible libc, or set RUNNER to an
executable that runs the arguments with the loader's libc. Local Mesa
26.3.3 via Vulkan loader 1.4.363 reported llvmpipe (LLVM 21.1.8, 256 bits),
API 1.4, timeline=1 queue=1 coherent=1 and exit 0. Separate missing path
and symbol runs required a loader diagnostic and returned 10 and 11.
This exercises the probe on Linux only.

## Darwin ARM64

Use SRC from the existing pinned cocotron-appkit tools/fetch.sh checkout.
The SDK owner can build just the client against the retained signed tree.

```sh
CLIENT_ONLY=1 SDK="$retained" ./darwin.sh "$sw" "$SRC/darling" "$work/client"
```

Run `$work/client/instance` as the main image under lookup dyld on
both signed layouts in fresh guests. With only the libSystem closure,
expect 10 for the default run and for --missing-path. A positive replay
needs an independently signed, strict provider in the initial closure
at /usr/lib/libvulkan.1.dylib with a direct strong vkGetInstanceProcAddr.
With that closure expect --missing-path 10, --missing-symbol 11 and no
arguments 0. Preserve the same closure for all three runs. Record device
output, exit and trap counts. The loader does no on-demand file mapping.
If the provider is absent, the symbol control cannot reach dlsym.

For the bounded driver compile without the binary SDK, run

```sh
unset SDK CLIENT_ONLY
./darwin.sh "$sw" "$SRC/darling" "$work/partial"
```

The script changes only a scratch clone. It removes Darwin Metal WSI and
its framework linkage, keeps KHR_surface and headless WSI, and configures
the direct dylib install name. It builds the entry points, feature and
instance queries, headless surface, Reactor memory and JIT interfaces,
marl and vk_system. It does not build LLVM or link a driver. The generated
`build/commands.txt` records the remaining vk_swiftshader target commands.
Full linking would also need a compatible C++ runtime, libSystem, the
generated -ldl dependency resolved and a review of signing and imports.

The ARM64 client object measured 6,296 bytes. Selected objects and two
archives totaled 666,392 bytes. Neither is a linked provider size.
The first local client link failed because the open header tree lacks
usr/lib/libSystem.B.dylib. Guest execution and driver size are unknown.
The 44-gap Ghostty graph has 7,938,024 packed bytes and 962 frames left.
Measure a standalone closure first, including mapped store, BSS and
alignment. Shader JIT and additional threads remain separate constraints.

## Inputs

Original probe and scripts. Google SwiftShader (Apache-2.0) includes
Khronos Vulkan headers (Apache-2.0 OR MIT) and third-party components
under separate licenses. The scripts verify the Darling and libc++ pins
and use open headers from those projects. Mesa Lavapipe is a local test
dependency. No third-party sources or binaries are distributed here.
