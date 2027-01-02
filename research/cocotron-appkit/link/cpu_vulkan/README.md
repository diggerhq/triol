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
usr/lib/libSystem.B.dylib. The SDK owner linked a 33,888-byte client.
On both signed layouts, default and --missing-path each exited 10
with 82 EL0 traps and zero EL1 traps. No driver was present.
The 44-gap Ghostty graph has 7,938,024 packed bytes and 962 frames left.
Measure a standalone closure first, including mapped store, BSS and
alignment. Shader JIT and additional threads remain separate constraints.

## Inputs

Original probe and scripts. Google SwiftShader (Apache-2.0) includes
Khronos Vulkan headers (Apache-2.0 OR MIT) and third-party components
under separate licenses. The scripts verify the Darling and libc++ pins
and use open headers from those projects. Mesa Lavapipe is a local test
dependency. No third-party sources or binaries are distributed here.

## Full driver objects and SDK link

Reuse the partial directory created by darwin.sh without SDK. Keep it at
the original path so CMake's paths stay valid. The first command
finishes the 35 direct objects and ten static archives, including
SwiftShader's bundled LLVM 10 backend. It does not build Iridium's LLVM 21.
Adjust the job count for the machine.

```sh
python3 -IB driver.py "$work/partial" --omit-providers -j 14
python3 -IB driver.py "$work/partial" --sdk "$retained" -j 14
```

The second command belongs on the SDK machine after a local source build.
Each mode writes a fresh directory (`omit` or `strict`) under the build
root and refuses to overwrite an earlier run. Both use ld64.lld with
undefined-symbol errors, the upstream export list, dead stripping,
chained fixups and ad hoc signing. Omission deliberately supplies no
system libraries. It must fail solely on unresolved names. The SDK
attempt supplies the real libc++.1, libc++abi and libSystem.B images
explicitly. No implicit -ldl, host libraries or framework search is used.
The script requires the direct entry point and the three ordered loads.
The SDK owner reported link `82040f42` at 17,852,832 bytes, 1,103 mapped
pages, 245 initializers and six TLV descriptors. All 369 chained imports
were required, including nine C++ new/delete weak lookups (ordinal -3).
There was no binder. These are link observations only.

Recheck the retained image without rebuilding or running it:

```sh
python3 -IB driver.py "$work/partial/strict/libvulkan.1.dylib" --sdk "$retained"
```

Return the driver and provider hashes, sorted import digest, ordinal
counts, nine lookup rows with export flags, and addend result for review.
The digest covers all lines of `imports.txt` sorted bytewise with LF
terminators (`LC_ALL=C sort imports.txt | sha256sum`). The audit refuses
to pass until the independently reviewed digest is in `sdk-imports.sha256`
beside the script. Do not generate that file from the run under test.

The proposed owner check requires a unique direct `[weak_def]` in the
real ARM64 libc++abi export trie for each special name. A reexport or a
driver-local definition cannot supply that evidence. Weak imports, other
special ordinals, binder references, addend-bearing import formats and
nonzero inline bind addends fail. Signature checks inspect metadata only.
Independent signature, closure and guest checks remain outstanding.

Run the saved `command.txt` from the Ninja build directory. See
`errors.txt` and `missing.txt` for diagnostics and `loads.txt` for archive
selection. Inputs in `sections.txt`, `units.txt` and `constructors.txt`
are counted before dead stripping, include zero-fill and omit final
alignment and linkedit. Archive members with ambiguous basenames are
reported as an upper bound. Only a linked image has final section
counts in `linked/` and chained bindings in `imports.txt`.

### ARM64 omission result

All 45 inputs compiled with LLVM 21.1.8, totaling 77,902,008 bytes.
The provider-free ld64.lld run selected 1,131 units with 32,148,029
section bytes before dead stripping, including 26,632,877 from LLVM 10.
It reported 369 distinct unresolved names with no other link errors.
Of those, 189 were C++ mangled names. Other references include
`_shm_open`, `_shm_unlink`, `_mmap`, `_mprotect`, `_pthread_create` and
`__tlv_bootstrap`. This measures demand with all providers omitted.
Only the SDK run can identify actual missing exports.

The selected inputs contained six TLV descriptors and 245 initializer
pointers. LLVM 10 contributed 241, with one each from libVulkan,
VkGetProcAddress, LLVMReactor and marl memory. Compare the final linked
initializer count plus the rest of the closure against the 64-entry
limit in runtime/start/src/handoff.rs before guest replay. The section
totals cannot establish whether the sealed image fits.
