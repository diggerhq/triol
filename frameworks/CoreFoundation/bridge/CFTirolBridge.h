/* CFTirolBridge.h: toll-free bridging for Tirol's CoreFoundation build.
 *
 * Tirol-original (R03), Apache-2.0. Included from the pinned upstream
 * CFInternal.h by patches/0001-tirol-objc-bridge.patch when
 * TIROL_CF_OBJC_BRIDGE is 1. Upstream's plain-C build defines
 * CF_IS_OBJC(...) as 0 and the dispatch macros as no-ops, so a Foundation
 * subclass of NSString passed to CFStringGetLength would be read as a CF
 * object. This header supplies the Darwin behaviour:
 *
 *  - A CF instance's isa is __CFRuntimeObjCClassTable[typeID] (upstream
 *    _CFRuntimeCreateInstance already stores __CFISAForTypeID(typeID)).
 *  - An object is "ObjC" for typeID when it is a tagged pointer, or its isa
 *    is neither the bridge class for typeID nor the constant-string class.
 *  - CF entry points that carry a dispatch site then message the object.
 *
 * Requirements: CF sources that contain dispatch sites are compiled as
 * Objective-C (-x objective-c, no ARC), and every selector used at a site is
 * declared with its real types (CFTirolBridgeSelectors.h). Build with
 * -Werror=objc-method-access so an undeclared selector, whose return type
 * would silently default to id (wrong register for double/struct returns),
 * fails the build instead.
 *
 * Invariants: no allocation, no locking; reads of the class table are the
 * upstream relaxed atomic loads (_GetCFRuntimeObjcClassAtIndex).
 */
#ifndef TIROL_CF_BRIDGE_H
#define TIROL_CF_BRIDGE_H

#if !defined(__OBJC__)
#error "TIROL_CF_OBJC_BRIDGE requires compiling CoreFoundation sources as Objective-C"
#endif
#if __has_feature(objc_arc)
#error "CoreFoundation is built without ARC"
#endif

#include "CFTirolBridgeSelectors.h"

/* Storage for the __NSCFConstantString class; see vectors/cfstring-layout.json. */
extern int __CFConstantStringClassReference[24];

/* arm64 Darwin objc tagged pointers have the top bit set. */
#define __CF_TIROL_TAGGED_MASK (1ULL << 63)

CF_INLINE Boolean __CFTirolIsObjC(CFTypeID typeID, const void *obj) {
    if (obj == NULL) return false;
    if (((uintptr_t)obj & __CF_TIROL_TAGGED_MASK) != 0) return true;
    uintptr_t isa = ((const CFRuntimeBase *)obj)->_cfisa;
    if (isa == __CFISAForTypeID(typeID)) return false;
    if (isa == (uintptr_t)__CFConstantStringClassReference) return false;
    return true;
}

#define CF_IS_OBJC(typeID, obj) __CFTirolIsObjC((typeID), (const void *)(obj))

#define CF_OBJC_FUNCDISPATCHV(typeID, ret, obj, ...) do { \
    if (CF_IS_OBJC(typeID, obj)) { return (ret)[(id)(obj) __VA_ARGS__]; } \
} while (0)

#define CF_OBJC_RETAINED_FUNCDISPATCHV(typeID, ret, obj, ...) CF_OBJC_FUNCDISPATCHV(typeID, ret, obj, __VA_ARGS__)

#define CF_OBJC_CALLV(obj, ...) [(id)(obj) __VA_ARGS__]

#define _CFTypeGetClass(obj) ((uintptr_t)((CFRuntimeBase *)(obj))->_cfisa)

/* Installs the toll-free class map (CFTirolBridge.c) via objc_lookUpClass. */
CF_PRIVATE void __CFTirolRegisterBridgedClasses(void);

#endif
