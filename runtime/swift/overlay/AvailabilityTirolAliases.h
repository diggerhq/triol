/* Tirol original (runtime/swift, L15). The newest open-source AvailabilityVersions
 * (157.2) names visionOS but not its `xros` spelling, which libdispatch and
 * libmalloc headers use. Map the alias onto the visionos macros it generates.
 * Appended to AvailabilityInternal.h by tools/mksysroot.sh (patch P2). */
#if defined(__API_AVAILABLE_PLATFORM_visionos) && !defined(__API_AVAILABLE_PLATFORM_xros)
#define __API_AVAILABLE_PLATFORM_xros(x) __API_AVAILABLE_PLATFORM_visionos(x)
#define __API_DEPRECATED_PLATFORM_xros(x,y) __API_DEPRECATED_PLATFORM_visionos(x,y)
#define __API_OBSOLETED_PLATFORM_xros(x,y,z) __API_OBSOLETED_PLATFORM_visionos(x,y,z)
#define __API_UNAVAILABLE_PLATFORM_xros __API_UNAVAILABLE_PLATFORM_visionos
#endif
