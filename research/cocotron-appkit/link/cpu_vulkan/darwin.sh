#!/bin/sh
# Run from this directory. Use a new output directory for each attempt.
set -eu
sw=$(realpath "$1")
darling=$(realpath "$2")
mkdir "$3"
out=$(realpath "$3")
rev=8c473a111d30c193683b93600b6f571940800d08
test "$(git -C "$sw" rev-parse HEAD)" = "$rev"
test "$(git -C "$darling" rev-parse HEAD)" = 2e20fd3dfb6c93ffa52a38288c779be77bd256a0
headers=$darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk
cpp=$darling/src/external/libcxx/include
test "$(git -C "$darling/src/external/libcxx" rev-parse HEAD)" = bdf7aa12d20d217bf600f3e429e611d44d0c0bf8
git -C "$sw" archive "$rev" include > "$out/headers.tar"
tar -xf "$out/headers.tar" -C "$out"
clang -target arm64-apple-macos14 -isysroot "$headers" -I"$out/include" \
    -O2 -Wall -Wextra -Werror -c instance.c -o "$out/instance.o"
wc -c "$out/instance.o"
llvm-nm -uj "$out/instance.o"
if [ -n "${SDK:-}" ]; then
    ld64.lld -arch arm64 -platform_version macos 14 14 -fixup_chains -no_uuid \
        -adhoc_codesign -Z -ignore_auto_link -undefined error -pagezero_size 0x4000 \
        -syslibroot "$SDK" "$out/instance.o" "$SDK/usr/lib/libSystem.B.dylib" -o "$out/instance"
    llvm-objdump --macho --dylibs-used "$out/instance"
    wc -c "$out/instance"
fi
[ "${CLIENT_ONLY:-0}" = 1 ] && exit 0
git clone -q --no-checkout "$sw" "$out/src"
git -C "$out/src" checkout -q --detach "$rev"
# Remove only Darwin window surfaces. Keep KHR_surface and EXT_headless_surface.
sed -i '791,796c\    set(OS_LIBS "")
853,854d' "$out/src/CMakeLists.txt"
sed -i '66,70d' "$out/src/src/WSI/CMakeLists.txt"
cat >> "$out/src/src/Vulkan/CMakeLists.txt" <<'CMAKE'

set_target_properties(vk_swiftshader PROPERTIES OUTPUT_NAME vulkan.1
    INSTALL_NAME_DIR /usr/lib BUILD_WITH_INSTALL_NAME_DIR ON)
CMAKE
cmake -S "$out/src" -B "$out/build" -G Ninja \
    -DCMAKE_POLICY_VERSION_MINIMUM=3.5 -DCMAKE_SYSTEM_NAME=Darwin \
    -DCMAKE_SYSTEM_PROCESSOR=arm64 -DCMAKE_OSX_ARCHITECTURES=arm64 \
    -DCMAKE_OSX_DEPLOYMENT_TARGET=14.0 -DCMAKE_OSX_SYSROOT="${SDK:-$headers}" \
    -DCMAKE_C_COMPILER=clang -DCMAKE_CXX_COMPILER=clang++ \
    -DCMAKE_ASM_COMPILER_TARGET=arm64-apple-macos14 \
    -DCMAKE_C_COMPILER_TARGET=arm64-apple-macos14 -DCMAKE_CXX_COMPILER_TARGET=arm64-apple-macos14 \
    -DCMAKE_AR="$(command -v llvm-ar)" -DCMAKE_RANLIB="$(command -v llvm-ranlib)" \
    -DCMAKE_LIBTOOL="$(command -v llvm-libtool-darwin)" \
    -DCMAKE_TRY_COMPILE_TARGET_TYPE=STATIC_LIBRARY \
    -DCMAKE_C_FLAGS="-isystem $headers/usr/include -DDARLING" \
    -DCMAKE_CXX_FLAGS="-nostdinc++ -isystem $cpp -isystem $headers/usr/include -DDARLING" \
    -DCMAKE_SHARED_LINKER_FLAGS="-fuse-ld=lld -Wl,-undefined,error,-fixup_chains,-adhoc_codesign" \
    -DCMAKE_BUILD_TYPE=MinSizeRel -DSWIFTSHADER_BUILD_TESTS=OFF -DREACTOR_BACKEND=LLVM
if grep -E 'MetalSurface.mm|VK_USE_PLATFORM_(MACOS_MVK|METAL_EXT)|-framework Metal' "$out/build/build.ninja"; then
    exit 1
fi
cd "$out/build"
set -- src/Vulkan/CMakeFiles/vk_swiftshader.dir/libVulkan.cpp.o \
    src/Vulkan/CMakeFiles/vk_swiftshader.dir/VkGetProcAddress.cpp.o \
    src/Vulkan/CMakeFiles/vk_swiftshader.dir/VkPhysicalDevice.cpp.o \
    src/WSI/CMakeFiles/vk_wsi.dir/HeadlessSurfaceKHR.cpp.o \
    src/Vulkan/CMakeFiles/vk_swiftshader.dir/VkInstance.cpp.o \
    src/Reactor/CMakeFiles/ReactorLLVM.dir/ExecutableMemory.cpp.o \
    src/Reactor/CMakeFiles/ReactorLLVM.dir/LLVMJIT.cpp.o
ninja -j3 "$@" marl vk_system
wc -c "$@" third_party/marl/libmarl.a src/System/libvk_system.a
llvm-nm -g "$1" | grep ' T _vkGetInstanceProcAddr$'
ninja -t commands vk_swiftshader > commands.txt
grep -q -- '-install_name /usr/lib/libvulkan.1.dylib' commands.txt
