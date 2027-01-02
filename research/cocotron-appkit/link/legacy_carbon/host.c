// SPDX-License-Identifier: Apache-2.0
#include "abi.h"
#define kTISPropertyInputSourceCategory CFSTR("category")
#define kTISPropertyInputSourceIsASCIICapable CFSTR("ascii")
#define kTISPropertyInputSourceIsEnabled CFSTR("enabled")
#define kTISCategoryKeyboardInputSource CFSTR("keyboard")
typedef double CFAbsoluteTime;
#include "host.inc"

static CFDictionaryRef layout(CFStringRef category, CFBooleanRef ascii, CFBooleanRef enabled)
{
    const void *keys[] = {kTISPropertyInputSourceCategory, kTISPropertyInputSourceIsASCIICapable,
                          kTISPropertyInputSourceIsEnabled};
    const void *values[] = {category, ascii, enabled};
    return CFDictionaryCreate(NULL, keys, values, 3, &kCFTypeDictionaryKeyCallBacks,
                              &kCFTypeDictionaryValueCallBacks);
}

int main(void)
{
    TSMDocumentID doc;
    const UInt32 tag = kTSMDocumentEnabledInputSourcesPropertyTag;
    assert(!NewTSMDocument(0, NULL, &doc, 0) && !ActivateTSMDocument(doc));
    int sentinel = 99;
    assert(!TSMSetDocumentProperty(doc, tag, sizeof sentinel, &sentinel));
    assert(TSMRemoveDocumentProperty(NULL, tag) == -2528);
    CFArrayRef list = TISCreateASCIICapableInputSourceList(layout(CFSTR("keyboard"), kCFBooleanTrue, kCFBooleanTrue));
    assert(CFArrayGetCount(list) == 1);
    assert(TSMSetDocumentProperty(NULL, 1, sizeof list, &list) == -2505);
    assert(!TSMSetDocumentProperty(NULL, tag, sizeof list, &list));
    assert(!TSMSetDocumentProperty(NULL, tag, sizeof list, &list));
    CFMutableArrayRef mutable = CFArrayCreateMutableCopy(NULL, 0, list);
    assert(!TSMSetDocumentProperty(NULL, tag, sizeof mutable, &mutable));
    CFArrayRemoveAllValues(mutable);
    CFRelease(mutable);
    CFRelease(list);
    assert(TSMSetDocumentProperty(NULL, tag, 0, NULL) == -50);
    assert(TSMSetDocumentProperty(NULL, tag, sizeof list, NULL) == -50);
    CFStringRef bad_type = CFSTR("invalid");
    assert(TSMSetDocumentProperty(NULL, tag, sizeof bad_type, &bad_type) == -50);
    list = NULL;
    assert(TSMSetDocumentProperty(NULL, tag, sizeof list, &list) == -50);
    CFArrayRef disabled = TISCreateASCIICapableInputSourceList(layout(CFSTR("keyboard"), kCFBooleanTrue, kCFBooleanFalse));
    assert(TSMSetDocumentProperty(NULL, tag, sizeof disabled, &disabled) == -50);
    CFRelease(disabled);
    UInt32 n = 0;
    assert(!TSMGetDocumentProperty(NULL, tag, 0, &n, NULL) && n == sizeof list);
    assert(TSMGetDocumentProperty(NULL, tag, n-1, &n, &list) == -2529 && !list);
    assert(!TSMGetDocumentProperty(NULL, tag, n, NULL, &list) && CFArrayGetCount(list) == 1);
    CFDictionaryRef cases[] = {NULL, layout(CFSTR("keyboard"), kCFBooleanFalse, kCFBooleanTrue),
                              layout(CFSTR("mouse"), kCFBooleanTrue, kCFBooleanTrue)};
    for (unsigned i = 0; i < 3; ++i) {
        CFArrayRef empty = TISCreateASCIICapableInputSourceList(cases[i]);
        assert(!CFArrayGetCount(empty));
        assert(!TSMSetDocumentProperty(NULL, tag, sizeof empty, &empty));
        CFRelease(empty);
        assert(!TSMGetDocumentProperty(NULL, tag, n, NULL, &list) && !CFArrayGetCount(list));
    }
    assert(!TSMRemoveDocumentProperty(NULL, tag));
    assert(TSMGetDocumentProperty(NULL, tag, n, NULL, &list) == -2528);
    assert(TSMRemoveDocumentProperty(NULL, tag) == -2528);
    int readback = 0;
    assert(TSMGetActiveDocument() == doc);
    assert(!TSMGetDocumentProperty(doc, tag, sizeof readback, NULL, &readback) && readback == sentinel);
    assert(!DeleteTSMDocument(doc));

    int64_t t;
    assert(!UCConvertCFAbsoluteTimeToLongDateTime(0, &t) && t == 3061152000LL);
    assert(!UCConvertCFAbsoluteTimeToLongDateTime(-978307200, &t) && t == 2082844800);
    assert(!UCConvertCFAbsoluteTimeToLongDateTime(-3061152000., &t) && !t);
    assert(!UCConvertCFAbsoluteTimeToLongDateTime(-3061152000.25, &t) && t == -1);
    assert(!UCConvertCFAbsoluteTimeToLongDateTime(-0.00001, &t) && t == 3061151999);
    assert(!UCConvertCFAbsoluteTimeToLongDateTime(0.999999999, &t) && t == 3061152000LL);
    assert(!setenv("TZ", "EST5EDT,M3.2.0,M11.1.0", 1));
    tzset();
    assert(!UCConvertCFAbsoluteTimeToLongDateTime(0, &t) && t == 3061152000LL - 5*3600);
    assert(!UCConvertCFAbsoluteTimeToLongDateTime(181*86400, &t) && t == 3061152000LL + 181*86400 - 4*3600);
    assert(UCConvertCFAbsoluteTimeToLongDateTime(0, NULL) == -50);
    double bad[] = {-0x1p63, __builtin_nan(""), __builtin_inf(), -__builtin_inf(), 0x1p63,
                    -0x1.0000000000001p63, 0x1.fffffffffffffp62};
    for (unsigned i = 0; i < sizeof bad / sizeof *bad; ++i) {
        t = 71;
        assert(UCConvertCFAbsoluteTimeToLongDateTime(bad[i], &t) == -50 && t == 71);
    }
    assert(!strcmp(GetMacOSStatusCommentString(-9814), "Certificate expired"));
    assert(!strcmp(GetMacOSStatusCommentString(-50), "Invalid parameter"));
    assert(!*GetMacOSStatusCommentString(INT32_MIN) && !*GetMacOSStatusCommentString(INT32_MAX));
}
