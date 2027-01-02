/* R03 bridge dispatch test (test configuration). Compiles the ObjC bridge
 * block cut from the pinned Darling CFInternal.h (tools/cut_bridge.py) with
 * entry points shaped like Darling's call sites (CFString.c, CFArray.c).
 * The objc runtime is a recording stub (stub_objc.c), standing in for R01.
 * TIROL_NO_BRIDGE=1 builds the same test on the block's plain-C '#else'
 * branch: the negative control, which must fail. */
#include "fake_cfinternal.h"
#include "selectors.h"
#include <stdio.h>
#include <string.h>
#if TIROL_NO_BRIDGE
#include "cf_bridge_stub.h"
#else
#include "cf_bridge_block.h"
#endif

enum { ID_STRING = 7, ID_ARRAY = 19 };
#define CF_PATH_LEN 1000
CFIndex T_CFStringGetLength(CFStringRef str) {
    CF_OBJC_FUNCDISPATCHV(ID_STRING, CFIndex, (NSString *)str, length);
    return CF_PATH_LEN;
}
UniChar T_CFStringGetCharacterAtIndex(CFStringRef str, CFIndex idx) {
    CF_OBJC_FUNCDISPATCHV(ID_STRING, UniChar, (NSString *)str, characterAtIndex:(NSUInteger)idx);
    return 'C';
}
typedef struct { CFIndex location, length; } CFRange;
void T_CFStringGetCharacters(CFStringRef str, CFRange range, UniChar *buffer) {
    CF_OBJC_FUNCDISPATCHV(ID_STRING, void, (NSString *)str, getCharacters:(unichar *)buffer range:NSMakeRange(range.location, range.length));
    buffer[0] = 'C';
}
CFIndex T_CFArrayGetCount(CFArrayRef a) {
    CF_OBJC_FUNCDISPATCHV(ID_ARRAY, CFIndex, (NSArray *)a, count);
    return CF_PATH_LEN;
}

struct fake_class { struct fake_class *isa; const char *name; };
uintptr_t __CFRuntimeObjCClassTable[__CFRuntimeClassTableSize];
void *__CFConstantStringClassReferencePtr;
CFTypeID CFStringGetTypeID(void) { return ID_STRING; }
extern char stub_last_sel[64];
extern uintptr_t stub_last_self;
extern NSUInteger stub_last_arg, stub_last_loc, stub_last_len;

static int fails;
#define EXPECT(c) do { if (!(c)) { printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)
#define OBJ(cls, tid) { (uintptr_t)(cls), { 0x80, (uint8_t)(tid), (uint8_t)((tid) >> 8), 0 }, 1 }

int main(void) {
    static struct fake_class root_meta = { &root_meta, "NSObject" };
    static struct fake_class meta_str = { &root_meta, "__NSCFString" }, NSCFString = { &meta_str, "__NSCFString" };
    static struct fake_class meta_arr = { &root_meta, "__NSCFArray" }, NSCFArray = { &meta_arr, "__NSCFArray" };
    static struct fake_class meta_type = { &root_meta, "__NSCFType" }, NSCFType = { &meta_type, "__NSCFType" };
    static struct fake_class meta_const = { &root_meta, "__NSCFConstantString" }, NSCFConstantString = { &meta_const, "__NSCFConstantString" };
    /* a second __NSCFConstantString, as a cache-served image carries */
    static struct fake_class meta_const2 = { &root_meta, "__NSCFConstantString" }, NSCFConstantString2 = { &meta_const2, "__NSCFConstantString" };
    static struct fake_class meta_user = { &root_meta, "MyString" }, UserSubclass = { &meta_user, "MyString" };

    for (int i = 0; i < __CFRuntimeClassTableSize; i++) __CFRuntimeObjCClassTable[i] = (uintptr_t)&NSCFType;
    __CFRuntimeObjCClassTable[ID_STRING] = (uintptr_t)&NSCFString;
    __CFRuntimeObjCClassTable[ID_ARRAY] = (uintptr_t)&NSCFArray;
    __CFConstantStringClassReferencePtr = &NSCFConstantString;

    CFRuntimeBase cfstr = OBJ(&NSCFString, ID_STRING);
    CFRuntimeBase conststr = OBJ(&NSCFConstantString, ID_STRING);
    CFRuntimeBase cachedconst = OBJ(&NSCFConstantString2, ID_STRING);
    CFRuntimeBase cfarr = OBJ(&NSCFArray, ID_ARRAY);
    CFRuntimeBase noisa = OBJ(0, ID_STRING);
    CFRuntimeBase objcstr = OBJ(&UserSubclass, 0);
    CFRuntimeBase fakeconst = OBJ(&NSCFConstantString2, ID_ARRAY);
    CFStringRef tagged = (CFStringRef)(uintptr_t)0x8000000000000a2aULL;

    /* CF objects, constant strings (ours and a cache-served image's) stay on the CF path. */
    stub_last_sel[0] = 0;
    EXPECT(T_CFStringGetLength((CFStringRef)&cfstr) == CF_PATH_LEN);
    EXPECT(T_CFStringGetLength((CFStringRef)&conststr) == CF_PATH_LEN);
    EXPECT(T_CFStringGetLength((CFStringRef)&cachedconst) == CF_PATH_LEN);
    EXPECT(T_CFStringGetLength((CFStringRef)&noisa) == CF_PATH_LEN);
    EXPECT(T_CFArrayGetCount((CFArrayRef)&cfarr) == CF_PATH_LEN);
    EXPECT(stub_last_sel[0] == 0);

    /* A true ObjC object (NSString subclass) is messaged, with its arguments. */
    EXPECT(T_CFStringGetLength((CFStringRef)&objcstr) == 5);
    EXPECT(strcmp(stub_last_sel, "length") == 0 && stub_last_self == (uintptr_t)&objcstr);
    EXPECT(T_CFStringGetCharacterAtIndex((CFStringRef)&objcstr, 3) == 'O');
    EXPECT(strcmp(stub_last_sel, "characterAtIndex:") == 0 && stub_last_arg == 3);
    UniChar buf[1] = {0};
    T_CFStringGetCharacters((CFStringRef)&objcstr, (CFRange){2, 7}, buf);
    EXPECT(strcmp(stub_last_sel, "getCharacters:range:") == 0 && stub_last_loc == 2 && stub_last_len == 7 && buf[0] == 'O');

    /* A same-named constant-string class on a non-string object is ObjC. */
    EXPECT(T_CFArrayGetCount((CFArrayRef)&fakeconst) == 5);

    /* Tagged pointers are always ObjC. */
    EXPECT(T_CFStringGetLength(tagged) == 5);
    EXPECT(stub_last_self == (uintptr_t)tagged);

    printf(fails ? "R03 bridge dispatch: FAIL (%d)\n" : "R03 bridge dispatch: PASS\n", fails);
    return fails != 0;
}
