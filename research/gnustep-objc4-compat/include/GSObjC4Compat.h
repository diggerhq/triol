/* SPDX-License-Identifier: Apache-2.0
 * Tirol N01-1-1 compat prefix header (original). Force-included with
 * `-include GSObjC4Compat.h` when libs-base is compiled against the objc4
 * runtime API for arm64-apple-macosx. Each fix sits between gap markers so the
 * check can drop one fix at a time (negative controls); see gaps.json.
 */
#ifndef GS_OBJC4_COMPAT_H
#define GS_OBJC4_COMPAT_H

/* GS_OBJC4_GAP G4 begin
 * The SDK's <AvailabilityMacros.h> defines MAC_OS_X_VERSION_MAX_ALLOWED (to
 * MAC_OS_X_VERSION_MIN_REQUIRED, 11.0 for this target). When libs-base's
 * <GNUstepBase/GSVersionMacros.h> is read after it, it takes that as a request
 * to restrict the API to macOS 11 (GS_OPENSTEP_V) and hides every GNUstep-only
 * declaration (OS_API_VERSION(GS_API_NONE, GS_API_NONE)), so a call such as
 * +[NSAutoreleasePool autoreleaseCountForObject:] loses its prototype and is
 * compiled as returning id. Reading GSVersionMacros.h first, before any SDK
 * header, leaves GS_OPENSTEP_V undefined (the full GNUstep API, as in a native
 * libs-base build). GSVersionMacros.h then defines MAC_OS_X_VERSION_MAX_ALLOWED
 * as GS_API_LATEST, and the SDK header keeps it (it defines it only if unset).
 */
#if defined(GNUSTEP_BASE_INTERNAL)
#include <GNUstepBase/GSVersionMacros.h>
#endif
/* GS_OBJC4_GAP G4 end */

/* GS_OBJC4_GAP G2 begin
 * libs-base calls the GNU runtime lookup objc_msg_lookup(id, SEL), which objc4
 * does not have. objc4's public equivalent is
 * class_getMethodImplementation(object_getClass(receiver), sel): the method's
 * IMP, or the runtime's forwarding entry when the class has none, so it is
 * never NULL for a live receiver. GNU returns a nil-returning method for a nil
 * receiver; libs-base only passes self here, so the shim returns NULL for nil
 * (and for a NULL selector) and the callers' NULL checks still hold.
 * The IMP is untyped (void (*)(void) on arm64): callers must cast it to the
 * method's exact prototype before calling it (gap G3, patches/).
 */
#if defined(__OBJC__) && !defined(__GNU_LIBOBJC__) && !defined(__GNUSTEP_RUNTIME__)
#include <objc/runtime.h>
#ifndef objc_msg_lookup
static inline IMP
GSObjC4MsgLookup(id receiver, SEL sel)
{
  if (receiver == nil || sel == 0)
    {
      return (IMP)0;
    }
  return class_getMethodImplementation(object_getClass(receiver), sel);
}
#define objc_msg_lookup(receiver, sel) GSObjC4MsgLookup((receiver), (sel))
#endif
#endif
/* GS_OBJC4_GAP G2 end */

#endif /* GS_OBJC4_COMPAT_H */
