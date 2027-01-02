// SPDX-License-Identifier: Apache-2.0
#include "detector.h"
#include <assert.h>
#include <stdio.h>

static DDScanQueryRef query(CFStringRef text)
{
    return DDScanQueryCreateFromString(NULL, text, CFRangeMake(0, CFStringGetLength(text)));
}

static void check_range(CFArrayRef a, CFIndex i, CFIndex start, CFIndex length)
{
    DDResultRef result = (DDResultRef)CFArrayGetValueAtIndex(a, i);
    assert(CFGetTypeID(result) == DDResultGetCFTypeID());
    CFRange range = DDResultGetRange(result);
    assert(range.location == start && range.length == length);
}

int main(void)
{
    assert(!DDScannerCreate(1, 0, NULL) && !DDScannerCreate(0, 1, NULL));
    DDScannerRef scanner = DDScannerCreate(0, 0, NULL);
    assert(scanner && !DDScannerCopyResultsWithOptions(scanner, 1));
    assert(!DDScanQueryCreateFromString(NULL, CFSTR("abc"), CFRangeMake(1, 2)));
    assert(!DDScanQueryCreateFromString(NULL, CFSTR("abc"), CFRangeMake(0, 4)));
    CFMutableStringRef text = CFStringCreateMutable(NULL, 0);
    const UniChar face[] = { 0xd83d, 0xde00 };
    CFStringAppendCharacters(text, face, 2);
    CFStringAppend(text, CFSTR(" (HTTPS://a.example), http://b.test/a%20b?x=1&y=2#z."));
    DDScanQueryRef q = query(text);
    CFStringDelete(text, CFRangeMake(0, CFStringGetLength(text)));
    CFRelease(text);
    assert(q && DDScannerScanQuery(scanner, q));
    CFRelease(q);
    assert(!DDScannerCopyResultsWithOptions(scanner, 2));
    CFArrayRef hits = DDScannerCopyResultsWithOptions(scanner, 1);
    assert(hits && CFArrayGetCount(hits) == 2);
    check_range(hits, 0, 4, 17);
    check_range(hits, 1, 24, sizeof("http://b.test/a%20b?x=1&y=2#z") - 1);
    DDResultRef saved = (DDResultRef)CFRetain(CFArrayGetValueAtIndex(hits, 0));
    q = query(CFSTR("xhttps://bad.test ftp://no.test https://-x.test http://x..test "
        "http://x.test@other.test http://x.test:80 https://x.test/a%zz http://x.test/a#b#c"));
    assert(DDScannerScanQuery(scanner, q));
    CFRelease(q);
    CFArrayRef none = DDScannerCopyResultsWithOptions(scanner, 1);
    assert(none && !CFArrayGetCount(none));
    CFRelease(none);
    // An oversized token must not produce a truncated hit or hide the next one.
    text = CFStringCreateMutable(NULL, 0);
    CFStringAppend(text, CFSTR("https://a.test/"));
    for (int i = 0; i < 2048; ++i)
        CFStringAppend(text, CFSTR("x"));
    CFIndex next = CFStringGetLength(text) + 1;
    CFStringAppend(text, CFSTR(" http://b.test"));
    q = query(text);
    CFRelease(text);
    assert(DDScannerScanQuery(scanner, q));
    CFRelease(q);
    CFArrayRef single = DDScannerCopyResultsWithOptions(scanner, 0);
    assert(single && CFArrayGetCount(single) == 1);
    check_range(single, 0, next, 13);
    CFRelease(single);
    assert(!DDScannerScanQuery(scanner, NULL));
    assert(!DDScannerCopyResultsWithOptions(scanner, 1));
    assert(DDResultGetRange((DDResultRef)scanner).location == kCFNotFound);
    CFRelease(scanner);
    check_range(hits, 0, 4, 17);
    CFRelease(hits);
    assert(DDResultGetRange(saved).length == 17);
    CFRelease(saved);
    puts("PASS DD URL ranges and ownership");
}
