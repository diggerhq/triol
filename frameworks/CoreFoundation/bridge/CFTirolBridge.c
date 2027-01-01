/* CFTirolBridge.c: installs the toll-free class map. Tirol-original (R03), Apache-2.0.
 *
 * Built as part of the patched upstream CoreFoundation (CFInternal.h in scope).
 * Called once from __CFInitialize (patch 0001) before any CF instance exists,
 * so the relaxed stores in _SetCFRuntimeObjcClass race with nothing.
 * Every slot from 1 up to the registered class count gets __NSCFType; the
 * toll-free types then get their concrete classes. A class the ObjC runtime
 * does not know (Foundation not loaded) leaves the __NSCFType fallback, or 0
 * if even that is missing, which makes CF_IS_OBJC treat only true ObjC
 * objects as ObjC. The table below is checked against
 * vectors/toll-free.json and the pinned runtime IDs by tools/check_bridge.py.
 */
#include "CFInternal.h"
#include "CFRuntime_Internal.h"

extern Class objc_lookUpClass(const char *name);

typedef struct { CFTypeID typeID; const char *className; } __CFTirolBridgeEntry;

/* BEGIN TOLL-FREE TABLE */
static const __CFTirolBridgeEntry __CFTirolBridgeTable[] = {
    { _kCFRuntimeIDCFString, "__NSCFString" },
    { _kCFRuntimeIDCFArray, "__NSCFArray" },
    { _kCFRuntimeIDCFDictionary, "__NSCFDictionary" },
    { _kCFRuntimeIDCFSet, "__NSCFSet" },
    { _kCFRuntimeIDCFData, "__NSCFData" },
    { _kCFRuntimeIDCFNumber, "__NSCFNumber" },
    { _kCFRuntimeIDCFBoolean, "__NSCFBoolean" },
    { _kCFRuntimeIDCFCharacterSet, "__NSCFCharacterSet" },
    { _kCFRuntimeIDCFAttributedString, "__NSCFAttributedString" },
    { _kCFRuntimeIDCFRunLoopTimer, "__NSCFTimer" },
    { _kCFRuntimeIDCFReadStream, "__NSCFInputStream" },
    { _kCFRuntimeIDCFWriteStream, "__NSCFOutputStream" },
};
/* END TOLL-FREE TABLE */

CF_PRIVATE void __CFTirolRegisterBridgedClasses(void) {
    uintptr_t base = (uintptr_t)objc_lookUpClass("__NSCFType");
    for (CFIndex idx = 1; idx < __CFRuntimeClassTableSize; idx++) {
        _SetCFRuntimeObjcClass(base, idx);
    }
    for (size_t i = 0; i < sizeof(__CFTirolBridgeTable) / sizeof(__CFTirolBridgeTable[0]); i++) {
        uintptr_t cls = (uintptr_t)objc_lookUpClass(__CFTirolBridgeTable[i].className);
        if (cls) _SetCFRuntimeObjcClass(cls, __CFTirolBridgeTable[i].typeID);
    }
}
