# Indium imports of Metal-enabled QuartzCore

Use the scratch inputs and output from the Metal layer probe in
[PR 623](https://github.com/diggerhq/triol/pull/623). With unwrapped LLVM
21.1.8 on PATH, run from research/cocotron-appkit.

```sh
python3 -IB link/indium.py "$scratch/src" "$scratch/metal/deps/indium" \
  "$scratch/vk" "$scratch/quartz-metal" "$scratch/indium-link"
```

This compiles the 49 C++ units in the pinned Indium target and its separate
IndiumKit layer. The scratch record ID uses the two record encoder inputs
and digest format of upstream cmake/translator-id.cmake with an explicit
diagnostic profile. No translation store is used. Indium 27ca5c6c is from
darlinghq/indium (see LICENSE and individual notices). Vulkan-Headers
2cd90f9d is from KhronosGroup (Apache-2.0 or MIT). All upstream sources,
headers and binaries stay in scratch.

QuartzCore c4326b51 preserves 1,164 exports. Its isolated flat imports
drop from 478 to 404 with 69 bindings to libindium and five to libindium_kit.
Leaving out the latter restores five unresolved presentation calls including
createWaylandSurface. Each .inputs file records the object and provider list
for rechecking against a larger runtime.

These diagnostic libraries still require dynamic lookup. libindium_kit
23e216a5 binds 74 names to libindium and has 84 flat imports. libindium
f59bea6b has 230, including 52 Iridium symbols and the host ELF bridge.
The pinned dynamic-vk.cpp opens libvulkan.so.1 through that bridge.
OpenGL.c separately expects native EGL and GL libraries. Binding the
Indium names supplies neither a guest Vulkan driver nor a GL context.
No library was loaded or GPU command executed. Do not stage these images.
