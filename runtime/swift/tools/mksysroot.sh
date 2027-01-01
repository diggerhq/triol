#!/bin/sh
# Assemble a header-only Darwin sysroot for arm64-apple-macosx from pinned Apple
# open-source releases (see ../PROVENANCE.json). No Apple SDK is used.
# Public headers only, processed the way each project's own install step does
# (Libc: its headers.sh; xnu: unifdef with the public SDK flag set from
# makedefs/MakeInc.def SINCFRAME_UNIFDEF; AvailabilityVersions: its CMake build).
# Usage: mksysroot.sh OSS_DIR OUT_SYSROOT      (needs cmake ninja perl ed unifdef)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
oss=$(cd "$1" && pwd); out=$2
rm -rf "$out"; mkdir -p "$out/usr/include"; out=$(cd "$out" && pwd)
inc=$out/usr/include
work=$out.work; rm -rf "$work"; mkdir -p "$work"
log=$work/log
cp_dir() { mkdir -p "$inc/$2"; cp -R "$oss/$1/." "$inc/$2/"; }
cp_h()   { mkdir -p "$(dirname "$inc/$2")"; cp "$oss/$1" "$inc/$2"; }

# 1. xnu public headers, unifdef'd as the public SDK install does.
XNU_UNIFDEF="-DXNU_PLATFORM_MacOSX -UXNU_PLATFORM_iPhoneOS -UXNU_PLATFORM_AppleTVOS -UXNU_PLATFORM_WatchOS \
 -UXNU_PLATFORM_BridgeOS -UXNU_PLATFORM_XROS -UXNU_PLATFORM_DriverKit \
 -UMACH_KERNEL_PRIVATE -UBSD_KERNEL_PRIVATE -UIOKIT_KERNEL_PRIVATE -ULIBKERN_KERNEL_PRIVATE \
 -ULIBSA_KERNEL_PRIVATE -UPEXPERT_KERNEL_PRIVATE -UXNU_KERNEL_PRIVATE -DMODULES_SUPPORTED \
 -UKERNEL_PRIVATE -UKERNEL -UPRIVATE -UDRIVERKIT -UEXCLAVEKIT -UEXCLAVECORE -D_OPEN_SOURCE_ \
 -D__OPEN_SOURCE__ -USCHED_TEST_HARNESS"
xnu_dir() {  # src dst
  mkdir -p "$inc/$2"
  ( cd "$oss/xnu/$1" && find . -name '*.h' ) | while read -r f; do
    mkdir -p "$(dirname "$inc/$2/$f")"
    # unifdef exits 1 when it changed something, 2 on error
    unifdef $XNU_UNIFDEF "$oss/xnu/$1/$f" > "$inc/$2/$f" || [ $? -ne 2 ]
  done
}
xnu_dir bsd/sys sys
xnu_dir bsd/machine machine
xnu_dir bsd/arm arm
xnu_dir bsd/i386 i386
xnu_dir bsd/net net
xnu_dir bsd/netinet netinet
xnu_dir bsd/uuid uuid
xnu_dir osfmk/mach mach
xnu_dir osfmk/mach_debug mach_debug
xnu_dir libsyscall/mach/mach mach
rm -f "$inc/mach/mach_right_private.h"
for h in gethostuuid.h spawn/spawn.h libproc/libproc.h; do   # Libsyscall public headers
  unifdef $XNU_UNIFDEF "$oss/xnu/libsyscall/wrappers/$h" > "$inc/$(basename "$h")" || [ $? -ne 2 ]
done
xnu_dir libkern/libkern libkern
for h in arch.h cpu_capabilities_public.h; do
  unifdef $XNU_UNIFDEF "$oss/xnu/osfmk/arm/$h" > "$inc/arm/$h" || [ $? -ne 2 ]
done
mkdir -p "$inc/os"
for h in base.h overflow.h; do
  unifdef $XNU_UNIFDEF "$oss/xnu/libkern/os/$h" > "$inc/os/$h" || [ $? -ne 2 ]
done
cp_h xnu/EXTERNAL_HEADERS/AssertMacros.h AssertMacros.h
cp_dir xnu/EXTERNAL_HEADERS/mach-o mach-o
cp_dir xnu/EXTERNAL_HEADERS/architecture architecture

# 2. AvailabilityVersions headers, then the two xnu headers generated from it.
mkdir -p "$work/av/obj"
cmake -G Ninja -S "$oss/AvailabilityVersions" -B "$work/av" -DSRCROOT="$oss/AvailabilityVersions" \
  -DOBJROOT="$work/av/obj" -DDSTROOT="$work/av/dst" -DAV_VERSION=AvailabilityVersions-pinned >>"$log" 2>&1
ninja -C "$work/av" install >>"$log" 2>&1
cp -R "$work/av/dst/usr/include/." "$inc/"
cat "$here/../overlay/AvailabilityTirolAliases.h" >> "$inc/AvailabilityInternal.h"   # patch P2
bash "$oss/xnu/bsd/sys/make_symbol_aliasing.sh" "$work/av/dst" "$inc/sys/_symbol_aliasing.h" >>"$log" 2>&1
bash "$oss/xnu/bsd/sys/make_posix_availability.sh" "$inc/sys/_posix_availability.h" >>"$log" 2>&1

# 3. Libc through its own header install script.
mkdir -p "$work/libc-dst" "$work/libc-derived"
( cd "$oss/Libc" && SRCROOT="$oss/Libc" DSTROOT="$work/libc-dst" SDK_INSTALL_HEADERS_ROOT= ARCHS=arm64 \
  VARIANT_PLATFORM_NAME=macosx PLATFORM_NAME=macosx DERIVED_FILES_DIR="$work/libc-derived" \
  bash xcodescripts/headers.sh ) >>"$log" 2>&1
chmod -R u+w "$work/libc-dst"
cp -R "$work/libc-dst/usr/include/." "$inc/"

# 4. libpthread, libplatform, libmalloc, dyld, libdispatch, libclosure, Libm, CarbonHeaders
cp_dir libpthread/include/pthread pthread
cp_dir libpthread/include/sys sys
for h in pthread.h pthread_impl.h sched.h qos.h; do cp "$inc/pthread/$h" "$inc/$h"; done
for h in lock.h os_sync_wait_on_address.h; do cp_h "libplatform/include/os/$h" "os/$h"; done
cp_dir libplatform/include/libkern libkern
cp_h libplatform/include/setjmp.h setjmp.h
cp_h libplatform/include/ucontext.h ucontext.h
for h in _malloc.h _malloc_type.h _platform.h _ptrcheck.h malloc.h; do cp_h "libmalloc/include/malloc/$h" "malloc/$h"; done
cp_h dyld/include/dlfcn.h dlfcn.h
for h in dyld.h fixup-chains.h utils.h; do cp_h "dyld/include/mach-o/$h" "mach-o/$h"; done
# Patch P1 (PROVENANCE.json): dyld.h uses DYLD_EXCLAVEKIT_UNAVAILABLE, which only
# Apple's internal SDK defines; define it empty, as it is for macOS.
{ printf '#ifndef DYLD_EXCLAVEKIT_UNAVAILABLE\n#define DYLD_EXCLAVEKIT_UNAVAILABLE\n#endif\n'; cat "$inc/mach-o/dyld.h"; } > "$work/dyld.h"
mv "$work/dyld.h" "$inc/mach-o/dyld.h"
mkdir -p "$inc/dispatch"
for h in base.h block.h data.h dispatch.h group.h introspection.h io.h object.h once.h queue.h \
         semaphore.h source.h time.h workloop.h dispatch_swift_shims.h; do cp_h "libdispatch/dispatch/$h" "dispatch/$h"; done
for h in object.h workgroup.h workgroup_base.h workgroup_interval.h workgroup_object.h workgroup_parallel.h clock.h; do
  cp_h "libdispatch/os/$h" "os/$h"
done
cp_h libclosure/Block.h Block.h
cp_h Libm/Source/ARM/math.h math.h
# CarbonHeaders' TargetConditionals.h predates arm64; use Tirol's original one.
cp "$here/../overlay/TargetConditionals.h" "$inc/TargetConditionals.h"

# 5. objc4 public headers: stand-in for R01 (runtime/objc/) until it lands.
mkdir -p "$inc/objc"
for h in NSObjCRuntime.h NSObject.h Object.h Protocol.h message.h objc-api.h objc-auto.h \
         objc-exception.h objc-sync.h objc.h runtime.h hashtable.h hashtable2.h objc-class.h \
         objc-runtime.h objc-load.h; do
  cp "$oss/objc4/runtime/$h" "$inc/objc/$h"
done

# 6. cctools mach-o/getsect.h; CF-1153.18 public headers (stand-in for R03's
#    CoreFoundation); Tirol stub Foundation header (stand-in for N01).
cp_h cctools/include/mach-o/getsect.h mach-o/getsect.h
cp_h CarbonHeaders/MacTypes.h MacTypes.h
cp_h CarbonHeaders/ConditionalMacros.h ConditionalMacros.h
fw="$out/System/Library/Frameworks"
mkdir -p "$fw/CoreFoundation.framework/Headers" "$fw/Foundation.framework/Headers"
for h in $(sed -n 's/^PUBLIC_HEADERS=//p' "$oss/CF/Makefile"); do
  cp "$oss/CF/$h" "$fw/CoreFoundation.framework/Headers/$h"
done
cp "$here/../tests/stubs/Foundation/Foundation.h" "$fw/Foundation.framework/Headers/Foundation.h"

# 7. Link-only TBD stubs (tools/mktbd.py) for libSystem, libc++ and libobjc:
#    stand-ins for L08/R01 and the libSystem owner's export lists.
mkdir -p "$out/usr/lib"
for l in libSystem:libSystem.B libc++:libc++.1 libobjc:libobjc.A; do
  cp "$here/../tests/stubs/tbd/${l%%:*}.tbd" "$out/usr/lib/${l%%:*}.tbd"
  cp "$here/../tests/stubs/tbd/${l%%:*}.tbd" "$out/usr/lib/${l#*:}.tbd"
done
# 8. SDKSettings.json (Tirol original, minimal): SDK version and the 1:1
#    macOS <-> Mac Catalyst version map clang/swiftc read for zippered output.
cat > "$out/SDKSettings.json" <<'JSON'
{"CanonicalName":"macosx27.0","Version":"27.0","MaximumDeploymentTarget":"27.0.99",
 "VersionMap":{"macOS_iOSMac":{"27.0":"27.0"},"iOSMac_macOS":{"27.0":"27.0"}}}
JSON
rm -rf "$work"
echo "sysroot: $out ($(find "$inc" -name '*.h' | wc -l) headers)"
