// Linux LP64 harness. R03 declares the shared subset of the CF interface.
#include "cf_api.h"
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef const struct __CFDate *CFDateRef;
typedef struct __CFSet *CFMutableSetRef;
typedef CFDictionaryKeyCallBacks CFSetCallBacks;
enum { kCFStringEncodingISOLatin1 = 0x201, kCFStringEncodingUTF16BE = 0x10000100,
       kCFNumberSInt16Type = 2 };

CFStringRef CFStringCreateWithBytes(CFAllocatorRef, const unsigned char *, CFIndex,
                                    CFStringEncoding, Boolean);
CFComparisonResult CFNumberCompare(CFNumberRef, CFNumberRef, void *);
extern const CFTimeInterval kCFAbsoluteTimeIntervalSince1970;
CFDateRef CFDateCreate(CFAllocatorRef, CFAbsoluteTime);
CFAbsoluteTime CFDateGetAbsoluteTime(CFDateRef);
CFTimeInterval CFDateGetTimeIntervalSinceDate(CFDateRef, CFDateRef);
CFMutableSetRef CFSetCreateMutable(CFAllocatorRef, CFIndex, const CFSetCallBacks *);
void CFSetAddValue(CFMutableSetRef, const void *);
const void *CFSetGetValue(CFMutableSetRef, const void *);
CFIndex CFSetGetCount(CFMutableSetRef);
CFHashCode CFHash(CFTypeRef);

#define CHECK(expr) do { if (!(expr)) { \
    fprintf(stderr, "FAIL %s line %d: %s\n", __func__, __LINE__, #expr); \
    exit(1); } } while (0)

static CFStringRef utf8(const char *s) {
    CFStringRef value = CFStringCreateWithCString(NULL, s, kCFStringEncodingUTF8);
    CHECK(value);
    return value;
}

static void encodings(void) {
    const unsigned char be[] = {0, 'A', 0xd8, 0x3d, 0xde, 0x80};
    CFStringRef rocket = CFStringCreateWithBytes(NULL, be, sizeof be, kCFStringEncodingUTF16BE, 0);
    CHECK(rocket && CFStringGetLength(rocket) == 3);
    char buf[8];
    CHECK(CFStringGetCString(rocket, buf, sizeof buf, kCFStringEncodingUTF8));
    CHECK(strcmp(buf, "A🚀") == 0);
    CHECK(!CFStringGetCString(rocket, buf, 5, kCFStringEncodingUTF8));
    CHECK(!CFStringGetCString(rocket, buf, sizeof buf, kCFStringEncodingISOLatin1));
    CFStringRef latin = CFStringCreateWithCString(NULL, "caf\xe9", kCFStringEncodingISOLatin1);
    CFStringRef cafe = utf8("café");
    CHECK(latin && CFEqual(latin, cafe) && CFHash(latin) == CFHash(cafe));
    CFRelease(cafe);
    CFRelease(latin);
    CFRelease(rocket);
}

static void numbers(void) {
    int16_t i = -257;
    double same = -257, more = -256.75, promoted = 0;
    int64_t wide = 0;
    CFNumberRef small = CFNumberCreate(NULL, kCFNumberSInt16Type, &i);
    CFNumberRef equal = CFNumberCreate(NULL, kCFNumberDoubleType, &same);
    CFNumberRef fraction = CFNumberCreate(NULL, kCFNumberDoubleType, &more);
    CHECK(small && equal && fraction);
    CHECK(CFNumberGetValue(small, kCFNumberSInt64Type, &wide) && wide == i);
    CHECK(CFNumberGetValue(small, kCFNumberDoubleType, &promoted) && promoted == same);
    CHECK(CFNumberCompare(small, equal, NULL) == 0);
    CHECK(CFNumberCompare(small, fraction, NULL) == -1);
    CHECK(CFNumberCompare(fraction, small, NULL) == 1);
    CFRelease(small);
    CFRelease(equal);
    CFRelease(fraction);
}

static void dates(void) {
    CHECK(kCFAbsoluteTimeIntervalSince1970 == 978307200);
    CFDateRef unix_epoch = CFDateCreate(NULL, -978307200);
    CFDateRef reference = CFDateCreate(NULL, 0);
    CFDateRef before = CFDateCreate(NULL, -0.25);
    CHECK(unix_epoch && reference && before);
    CHECK(CFDateGetAbsoluteTime(reference) == 0);
    CHECK(CFDateGetAbsoluteTime(before) == -0.25);
    CHECK(CFDateGetTimeIntervalSinceDate(reference, unix_epoch) == 978307200);
    CHECK(CFDateGetTimeIntervalSinceDate(before, reference) == -0.25);
    CFRelease(before);
    CFRelease(reference);
    CFRelease(unix_epoch);
}

// Stack keys live until both collections are destroyed. Deliberate collisions
// require the equality callback to discriminate by value rather than address.
static unsigned retains, releases, hashes, equals;
static const void *keep(CFAllocatorRef a, const void *p) {
    (void)a;
    retains++;
    return p;
}
static void drop(CFAllocatorRef a, const void *p) {
    (void)a;
    (void)p;
    releases++;
}
static Boolean equal_key(const void *a, const void *b) {
    equals++;
    return *(const int *)a == *(const int *)b;
}
static CFHashCode collide(const void *p) {
    (void)p;
    hashes++;
    return 7;
}

static void collections(void) {
    const CFDictionaryKeyCallBacks callbacks = {0, keep, drop, NULL, equal_key, collide};
    int a = 12, alias = 12, b = 27;
    CFMutableDictionaryRef d = CFDictionaryCreateMutable(NULL, 0, &callbacks, NULL);
    CHECK(d);
    CFDictionarySetValue(d, &a, &a);
    CFDictionarySetValue(d, &b, &b);
    CHECK(CFDictionaryGetValue(d, &alias) == &a);
    CFDictionarySetValue(d, &alias, &b);
    CHECK(CFDictionaryGetCount(d) == 2 && CFDictionaryGetValue(d, &a) == &b);
    CFDictionaryRemoveValue(d, &alias);
    CHECK(!CFDictionaryGetValue(d, &a) && CFDictionaryGetValue(d, &b) == &b);
    CFRelease(d);
    CHECK(hashes && equals && retains >= 2 && retains == releases);

    hashes = equals = retains = releases = 0;
    CFMutableSetRef s = CFSetCreateMutable(NULL, 0, &callbacks);
    CHECK(s);
    CFSetAddValue(s, &a);
    CFSetAddValue(s, &b);
    CFSetAddValue(s, &alias);
    CHECK(CFSetGetCount(s) == 2);
    CHECK(CFSetGetValue(s, &alias) == &a && CFSetGetValue(s, &b) == &b);
    CFRelease(s);
    CHECK(hashes && equals && retains >= 2 && retains == releases);
}

static void plist(CFIndex format, const char *magic) {
    CFMutableDictionaryRef d = CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks,
                                                         &kCFTypeDictionaryValueCallBacks);
    CFStringRef key = utf8("café & <tea>");
    int64_t n = -4294967297LL;
    CFNumberRef value = CFNumberCreate(NULL, kCFNumberSInt64Type, &n);
    CHECK(d && value);
    CFDictionarySetValue(d, key, value);
    CFStringRef flag = utf8("flag");
    CFDictionarySetValue(d, flag, kCFBooleanTrue);
    CFRelease(flag);
    CFDataRef data = CFPropertyListCreateData(NULL, d, format, 0, NULL);
    CHECK(data && CFDataGetLength(data) >= (CFIndex)strlen(magic));
    CHECK(memcmp(CFDataGetBytePtr(data), magic, strlen(magic)) == 0);
    CFIndex detected = 0;
    CFPropertyListRef copy = CFPropertyListCreateWithData(NULL, data, kCFPropertyListImmutable,
                                                         &detected, NULL);
    CHECK(copy && detected == format && CFEqual(copy, d));
    CFRelease(copy);
    CFRelease(data);
    CFRelease(value);
    CFRelease(key);
    CFRelease(d);
}

int main(int argc, char **argv) {
    if (argc == 6) {
        CFStringRef a = utf8(argv[2]), b = utf8(argv[3]);
        long result = CFStringCompare(a, b, strtoul(argv[4], NULL, 10));
        CFRelease(a);
        CFRelease(b);
        long expected = strtol(argv[5], NULL, 10);
        if (result != expected) {
            fprintf(stderr, "FAIL %s expected %ld got %ld\n", argv[1], expected, result);
            return 1;
        }
        printf("PASS %s\n", argv[1]);
        return 0;
    }
    CHECK(argc == 1);
    encodings();
    numbers();
    dates();
    collections();
    plist(kCFPropertyListXMLFormat_v1_0, "<?xml");
    plist(kCFPropertyListBinaryFormat_v1_0, "bplist00");
    puts("PASS encodings numbers dates dictionary set plist-xml plist-binary");
    return 0;
}
