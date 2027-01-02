# Tirol L15: per-language link options for cross-linking Darwin arm64 on Linux.
# -mlinker-version: clang only passes -platform_version to a linker it believes
# is ld64 >= 520; on a Linux host it cannot ask. -lobjc: Apple links libobjc
# through module autolinking, which this header-only sysroot does not provide.
add_link_options(
  "$<$<LINK_LANGUAGE:C,CXX,OBJC,OBJCXX>:--ld-path=${TIROL_LD64};-mlinker-version=1115;-lobjc>"
  "$<$<LINK_LANGUAGE:Swift>:-ld-path=${TIROL_LD64};SHELL:-Xclang-linker -mlinker-version=1115;-lobjc>")
# Dylib versions. Mac-built apps record compatibility version 1.0.0 for
# /usr/lib/swift/*.dylib, and dyld refuses a dylib whose compatibility version
# is lower, so 1.0.0 is required. The current version Apple ships is not
# known without the reference Mac (unknown U2 in PROVENANCE.json).
set(TIROL_SWIFT_DYLIB_CURRENT_VERSION "6.4.4" CACHE STRING "")
add_link_options(
  "$<$<STREQUAL:$<TARGET_PROPERTY:TYPE>,SHARED_LIBRARY>:LINKER:-compatibility_version,1.0.0;LINKER:-current_version,${TIROL_SWIFT_DYLIB_CURRENT_VERSION}>")

# Only Core calls the platform helpers. Keep the builtins private to it.
add_link_options("$<$<STREQUAL:$<TARGET_PROPERTY:NAME>,swiftCore>:${TIROL_VERSION_OBJECT}>")
