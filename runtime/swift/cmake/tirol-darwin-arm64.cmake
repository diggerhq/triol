# Cross toolchain file: Linux host -> arm64-apple-macosx, no Apple SDK.
# Needs TIROL_SWIFT_TOOLCHAIN (swift.org Linux toolchain usr/ dir) and
# TIROL_SYSROOT (from tools/mksysroot.sh). Tirol original.
set(CMAKE_SYSTEM_NAME Darwin)
set(CMAKE_SYSTEM_PROCESSOR arm64)
set(CMAKE_OSX_ARCHITECTURES arm64 CACHE STRING "")
set(CMAKE_OSX_SYSROOT "${TIROL_SYSROOT}" CACHE PATH "")
set(CMAKE_C_COMPILER "${TIROL_SWIFT_TOOLCHAIN}/bin/clang")
set(CMAKE_CXX_COMPILER "${TIROL_SWIFT_TOOLCHAIN}/bin/clang++")
set(CMAKE_Swift_COMPILER "${TIROL_SWIFT_TOOLCHAIN}/bin/swiftc")
set(CMAKE_AR "${TIROL_SWIFT_TOOLCHAIN}/bin/llvm-ar" CACHE FILEPATH "")
set(CMAKE_RANLIB "${TIROL_SWIFT_TOOLCHAIN}/bin/llvm-ranlib" CACHE FILEPATH "")
set(CMAKE_NM "${TIROL_SWIFT_TOOLCHAIN}/bin/llvm-nm" CACHE FILEPATH "")
set(CMAKE_OBJDUMP "${TIROL_SWIFT_TOOLCHAIN}/bin/llvm-objdump" CACHE FILEPATH "")
set(CMAKE_STRIP "${TIROL_SWIFT_TOOLCHAIN}/bin/llvm-objcopy" CACHE FILEPATH "")
find_program(TIROL_INSTALL_NAME_TOOL NAMES llvm-install-name-tool install_name_tool REQUIRED)
set(CMAKE_INSTALL_NAME_TOOL "${TIROL_INSTALL_NAME_TOOL}" CACHE FILEPATH "")
set(CMAKE_C_COMPILER_WORKS YES)
set(CMAKE_CXX_COMPILER_WORKS YES)
set(CMAKE_Swift_COMPILER_WORKS YES)
set(CMAKE_FIND_ROOT_PATH "${TIROL_SYSROOT}")
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)
# The swift.org Linux toolchain's lld is built without Mach-O support, so link
# with an LLVM ld64.lld given as TIROL_LD64 (LLVM 19 tested). No Apple ld,
# codesign or dsymutil. Link-time libraries come from TBD stubs in
# TIROL_SYSROOT/usr/lib (tools/mktbd.py), never from an SDK.
set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)
# LLD rebases the absolute immortal refcount in read-only static arrays.
# Use Swift's runtime initialization path for static objects instead.
set(CMAKE_Swift_FLAGS_INIT "-Xfrontend -disable-readonly-static-objects -sdk ${TIROL_SYSROOT} -ld-path=${TIROL_LD64}")

# Link flags are per link language (swiftc and clang spell them differently),
# so they are added from a project include rather than CMAKE_*_LINKER_FLAGS.
# -mlinker-version: clang only passes -platform_version to a linker it believes
# is ld64 >= 520; on a Linux host it cannot ask. -lobjc: Apple links libobjc
# through module autolinking, which this header-only sysroot does not provide.
set(CMAKE_PROJECT_INCLUDE "${CMAKE_CURRENT_LIST_DIR}/tirol-link-options.cmake" CACHE FILEPATH "")
