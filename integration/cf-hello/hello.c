// Original R03-2 sample. Use R03's open probe declarations when available.
#ifdef R03_HEADER
#include R03_HEADER
#else
#include "tests/api.h"
#endif
extern void CFShow(CFTypeRef);
extern long write(int, const void *, unsigned long);

// C06 uses eager binds. Keep the public signatures, including Darwin varargs.
#define BIND(f) static __typeof__(&f) volatile const call_##f = f
BIND(CFStringCreateWithCString);
BIND(CFStringCreateWithFormat);
BIND(CFStringGetCString);
BIND(CFArrayCreateMutable);
BIND(CFArrayAppendValue);
BIND(CFArrayGetCount);
BIND(CFArrayGetValueAtIndex);
BIND(CFPropertyListCreateData);
BIND(CFPropertyListCreateWithData);
BIND(CFEqual);
BIND(CFShow);
BIND(CFRelease);
BIND(write);

int main(void) {
#ifdef WRONG_ENCODING
    const CFStringEncoding input = 0x0201; // ISO Latin-1
#else
    const CFStringEncoding input = kCFStringEncodingUTF8;
#endif
    CFStringRef city = call_CFStringCreateWithCString(0, "Kitzb\xc3\xbc" "hel", input);
    CFStringRef region = call_CFStringCreateWithCString(0, "Tirol", kCFStringEncodingUTF8);
    CFStringRef format = call_CFStringCreateWithCString(0, "%@, %@ (%ld)\n", kCFStringEncodingUTF8);
    CFMutableArrayRef places = call_CFArrayCreateMutable(0, 0, &kCFTypeArrayCallBacks);
    CFDataRef data = 0;
    CFPropertyListRef copy = 0;
    CFStringRef line = 0;
    CFIndex kind = 0;
    char out[96];
    int status = 1;
    if (!city || !region || !format || !places) goto done;
    call_CFArrayAppendValue(places, city);
    call_CFArrayAppendValue(places, region);
    data = call_CFPropertyListCreateData(0, places, kCFPropertyListXMLFormat_v1_0, 0, 0);
    if (!data) goto done;
    copy = call_CFPropertyListCreateWithData(0, data, kCFPropertyListImmutable, &kind, 0);
    if (!copy || kind != kCFPropertyListXMLFormat_v1_0 || !call_CFEqual(places, copy)) goto done;
    CFIndex count = call_CFArrayGetCount(copy);
    if (count != 2) goto done;
    CFStringRef first = call_CFArrayGetValueAtIndex(copy, 0);
    CFStringRef second = call_CFArrayGetValueAtIndex(copy, 1);
    line = call_CFStringCreateWithFormat(0, 0, format, first, second, count);
    if (!line || !call_CFStringGetCString(line, out, sizeof out, kCFStringEncodingUTF8)) goto done;
    long n = 0;
    while (out[n]) ++n;
    if (call_write(1, out, n) != n) goto done;
    call_CFShow(second);
    status = 0;
done:
    if (line) call_CFRelease(line);
    if (copy) call_CFRelease(copy);
    if (data) call_CFRelease(data);
    if (places) call_CFRelease(places);
    if (format) call_CFRelease(format);
    if (region) call_CFRelease(region);
    if (city) call_CFRelease(city);
    return status;
}
