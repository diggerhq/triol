/* R03 bridge dispatch test (test configuration). The four entry points copy
 * the shape of upstream call sites (CFString.c:2101, 2135, 2167, CFArray.c);
 * objc_msgSend is a recording stub (stub_objc.c), standing in for R01. */
#include "fake_cfinternal.h"
#include <stdio.h>
#include <string.h>

#if TIROL_NO_BRIDGE /* negative control: upstream's plain-C macros */
#define CF_OBJC_FUNCDISPATCHV(typeID, obj, ...) do { } while (0)
#define CF_IS_OBJC(typeID, obj) (0)
#include "CFTirolBridgeSelectors.h"
int __CFConstantStringClassReference[24];
#else
#include "CFTirolBridge.h"
#endif

#define CF_PATH_LEN 1000
CFIndex T_CFStringGetLength(CFStringRef str) {
    CF_OBJC_FUNCDISPATCHV(_kCFRuntimeIDCFString, CFIndex, (NSString *)str, length);
    return CF_PATH_LEN;
}
UniChar T_CFStringGetCharacterAtIndex(CFStringRef str, CFIndex idx) {
    CF_OBJC_FUNCDISPATCHV(_kCFRuntimeIDCFString, UniChar, (NSString *)str, characterAtIndex:(NSUInteger)idx);
    return 'C';
}
typedef struct { CFIndex location, length; } CFRange;
void T_CFStringGetCharacters(CFStringRef str, CFRange range, UniChar *buffer) {
    CF_OBJC_FUNCDISPATCHV(_kCFRuntimeIDCFString, void, (NSString *)str, getCharacters:(unichar *)buffer range:NSMakeRange(range.location, range.length));
    buffer[0] = 'C';
}
CFIndex T_CFArrayGetCount(CFArrayRef a) {
    CF_OBJC_FUNCDISPATCHV(_kCFRuntimeIDCFArray, CFIndex, (NSArray *)a, count);
    return CF_PATH_LEN;
}

uintptr_t test_objc_class_table[__CFRuntimeClassTableSize];
#if !TIROL_NO_BRIDGE
int __CFConstantStringClassReference[24]; /* CF owns this storage */
#endif
extern char stub_last_sel[64];
extern uintptr_t stub_last_self;
extern NSUInteger stub_last_arg, stub_last_loc, stub_last_len;

static int fails;
#define EXPECT(c) do { if (!(c)) { printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

int main(void) {
    static uintptr_t NSCFString[4], NSCFArray[4], NSCFType[4], UserSubclass[4];
    for (int i = 1; i < __CFRuntimeClassTableSize; i++) test_objc_class_table[i] = (uintptr_t)NSCFType;
    test_objc_class_table[_kCFRuntimeIDCFString] = (uintptr_t)NSCFString;
    test_objc_class_table[_kCFRuntimeIDCFArray] = (uintptr_t)NSCFArray;

    CFRuntimeBase cfstr = { (uintptr_t)NSCFString, 0x780 };
    CFRuntimeBase conststr = { (uintptr_t)__CFConstantStringClassReference, 0x7c8 };
    CFRuntimeBase objcstr = { (uintptr_t)UserSubclass, 0 };
    CFRuntimeBase cfarr = { (uintptr_t)NSCFArray, 0x1380 };
    CFStringRef tagged = (CFStringRef)(uintptr_t)0x8000000000000a2aULL;

    /* CF objects and constant strings stay on the CF path. */
    stub_last_sel[0] = 0;
    EXPECT(T_CFStringGetLength((CFStringRef)&cfstr) == CF_PATH_LEN);
    EXPECT(T_CFStringGetLength((CFStringRef)&conststr) == CF_PATH_LEN);
    EXPECT(T_CFArrayGetCount((CFArrayRef)&cfarr) == CF_PATH_LEN);
    EXPECT(stub_last_sel[0] == 0);

    /* A true ObjC object (NSString subclass) is messaged. */
    EXPECT(T_CFStringGetLength((CFStringRef)&objcstr) == 5);
    EXPECT(strcmp(stub_last_sel, "length") == 0 && stub_last_self == (uintptr_t)&objcstr);
    EXPECT(T_CFStringGetCharacterAtIndex((CFStringRef)&objcstr, 3) == 'O');
    EXPECT(strcmp(stub_last_sel, "characterAtIndex:") == 0 && stub_last_arg == 3);
    UniChar buf[1] = {0};
    T_CFStringGetCharacters((CFStringRef)&objcstr, (CFRange){2, 7}, buf);
    EXPECT(strcmp(stub_last_sel, "getCharacters:range:") == 0 && stub_last_loc == 2 && stub_last_len == 7 && buf[0] == 'O');

    /* A CF array passed where a string is expected is not the string bridge
       class, so it is messaged (Darwin behaviour: CF_IS_OBJC is per typeID). */
    EXPECT(T_CFStringGetLength((CFStringRef)&cfarr) == 5);

    /* Tagged pointers are always ObjC. */
    EXPECT(T_CFStringGetLength(tagged) == 5);
    EXPECT(stub_last_self == (uintptr_t)tagged);

    printf(fails ? "R03 bridge dispatch: FAIL (%d)\n" : "R03 bridge dispatch: PASS\n", fails);
    return fails != 0;
}
