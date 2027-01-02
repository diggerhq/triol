/* R03 probe: a Mac-built C tool exercising CFString, CFArray, CFDictionary,
 * CFRunLoop timers and CFPropertyList round trips. Tirol-original, Apache-2.0.
 * Output is deterministic (no addresses, times or locale-dependent text) so
 * a Mac capture and a Tirol guest run compare byte for byte. Exit 0 only if
 * every internal check holds. */
#include "cf_api.h"

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %d\n", __LINE__); fails++; } } while (0)

static void show(const char *tag, CFStringRef s) {
    char buf[256];
    if (!CFStringGetCString(s, buf, sizeof buf, kCFStringEncodingUTF8)) { printf("%s <unconvertible>\n", tag); fails++; return; }
    printf("%s %s\n", tag, buf);
}

static CFComparisonResult cmp(const void *a, const void *b, void *ctx) {
    (void)ctx;
    return CFStringCompare((CFStringRef)a, (CFStringRef)b, 0);
}

static void string_tests(void) {
    CFStringRef k = CFSTR("Hello");
    CHECK(CFGetTypeID(k) == CFStringGetTypeID());
    printf("string.typeid %ld\n", (long)CFStringGetTypeID());
    printf("string.len %ld\n", (long)CFStringGetLength(k));
    CFMutableStringRef m = CFStringCreateMutableCopy(0, 0, k);
    CFStringAppend(m, CFSTR(", caf\u00e9"));
    show("string.append", m);
    printf("string.append.len %ld\n", (long)CFStringGetLength(m));
    CFStringUppercase(m, 0);
    show("string.upper", m);
    CFStringRef f = CFStringCreateWithFormat(0, 0, CFSTR("%d-%@-%s"), 42, CFSTR("x"), "y");
    show("string.format", f);
    printf("string.cmp.ci %ld\n", (long)CFStringCompare(CFSTR("abc"), CFSTR("ABC"), kCFCompareCaseInsensitive));
    CFRange r = CFStringFind(m, CFSTR("CAF"), 0);
    printf("string.find %ld %ld\n", (long)r.location, (long)r.length);
    CFArrayRef parts = CFStringCreateArrayBySeparatingStrings(0, CFSTR("b,a,c"), CFSTR(","));
    printf("string.split %ld\n", (long)CFArrayGetCount(parts));
    CFStringRef joined = CFStringCreateByCombiningStrings(0, parts, CFSTR("+"));
    show("string.join", joined);
    CFStringRef u = CFStringCreateWithCString(0, "a\xf0\x9f\x98\x80z", kCFStringEncodingUTF8);
    printf("string.utf16len %ld\n", (long)CFStringGetLength(u));
    CFRelease(u); CFRelease(joined); CFRelease(parts); CFRelease(f); CFRelease(m);
}

static void array_tests(void) {
    CFMutableArrayRef a = CFArrayCreateMutable(0, 0, &kCFTypeArrayCallBacks);
    CFArrayAppendValue(a, CFSTR("pear"));
    CFArrayAppendValue(a, CFSTR("apple"));
    CFArrayAppendValue(a, CFSTR("fig"));
    CHECK(CFGetTypeID(a) == CFArrayGetTypeID());
    printf("array.typeid %ld\n", (long)CFArrayGetTypeID());
    CFArraySortValues(a, (CFRange){0, CFArrayGetCount(a)}, cmp, 0);
    for (CFIndex i = 0; i < CFArrayGetCount(a); i++) show("array.sorted", CFArrayGetValueAtIndex(a, i));
    CFRelease(a);
}

static void dict_tests(void) {
    CFMutableDictionaryRef d = CFDictionaryCreateMutable(0, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    long long v = 7;
    CFNumberRef n = CFNumberCreate(0, kCFNumberSInt64Type, &v);
    CFDictionarySetValue(d, CFSTR("seven"), n);
    CFDictionarySetValue(d, CFSTR("name"), CFSTR("tirol"));
    CFDictionarySetValue(d, CFSTR("gone"), kCFBooleanTrue);
    CFDictionaryRemoveValue(d, CFSTR("gone"));
    printf("dict.typeid %ld\n", (long)CFDictionaryGetTypeID());
    printf("dict.count %ld\n", (long)CFDictionaryGetCount(d));
    long long out = 0;
    CHECK(CFNumberGetValue(CFDictionaryGetValue(d, CFSTR("seven")), kCFNumberSInt64Type, &out));
    printf("dict.seven %lld\n", out);
    show("dict.name", CFDictionaryGetValue(d, CFSTR("name")));
    printf("dict.missing %d\n", CFDictionaryGetValue(d, CFSTR("nope")) == 0);
    CFRelease(n); CFRelease(d);
}

static int ticks;
static void on_timer(CFRunLoopTimerRef t, void *info) {
    (void)info;
    printf("runloop.tick %d\n", ++ticks);
    if (ticks == 3) { CFRunLoopTimerInvalidate(t); CFRunLoopStop(CFRunLoopGetCurrent()); }
}

static void runloop_tests(void) {
    CFRunLoopTimerRef t = CFRunLoopTimerCreate(0, CFAbsoluteTimeGetCurrent() + 0.01, 0.01, 0, 0, on_timer, 0);
    CFRunLoopAddTimer(CFRunLoopGetCurrent(), t, kCFRunLoopDefaultMode);
    int why = CFRunLoopRunInMode(kCFRunLoopDefaultMode, 5.0, 0);
    printf("runloop.result %d ticks %d\n", why, ticks);
    CHECK(why == kCFRunLoopRunStopped && ticks == 3);
    CFRelease(t);
}

static void plist_roundtrip(CFPropertyListRef p, CFIndex fmt, const char *tag) {
    CFErrorRef err = 0;
    CFDataRef data = CFPropertyListCreateData(0, p, fmt, 0, &err);
    CHECK(data != 0 && err == 0);
    if (!data) return;
    const unsigned char *b = CFDataGetBytePtr(data);
    unsigned long h = 5381;
    for (CFIndex i = 0; i < CFDataGetLength(data); i++) h = (h * 33) ^ b[i];
    printf("plist.%s.bytes %ld djb2 %08lx\n", tag, (long)CFDataGetLength(data), h & 0xffffffffUL);
    CFIndex got = 0;
    CFPropertyListRef back = CFPropertyListCreateWithData(0, data, kCFPropertyListImmutable, &got, &err);
    printf("plist.%s.format %ld equal %d\n", tag, (long)got, back != 0 && CFEqual(p, back));
    CHECK(back && CFEqual(p, back) && got == fmt);
    if (back) CFRelease(back);
    CFRelease(data);
}

static void plist_tests(void) {
    CFMutableDictionaryRef d = CFDictionaryCreateMutable(0, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    CFMutableArrayRef a = CFArrayCreateMutable(0, 0, &kCFTypeArrayCallBacks);
    double pi = 3.25;
    CFNumberRef n = CFNumberCreate(0, kCFNumberDoubleType, &pi);
    CFArrayAppendValue(a, CFSTR("one"));
    CFArrayAppendValue(a, n);
    CFArrayAppendValue(a, kCFBooleanFalse);
    CFDictionarySetValue(d, CFSTR("list"), a);
    CFDictionarySetValue(d, CFSTR("title"), CFSTR("caf\u00e9 \u65e5\u672c"));
    plist_roundtrip(d, kCFPropertyListXMLFormat_v1_0, "xml");
    plist_roundtrip(d, kCFPropertyListBinaryFormat_v1_0, "binary");
    CFRelease(n); CFRelease(a); CFRelease(d);
}

int main(void) {
    string_tests();
    array_tests();
    dict_tests();
    runloop_tests();
    plist_tests();
    printf("probe.end fails %d\n", fails);
    return fails != 0;
}
