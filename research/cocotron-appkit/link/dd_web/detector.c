// SPDX-License-Identifier: Apache-2.0
#include "detector.h"
#include <CoreFoundation/CFRuntime.h>
#include <pthread.h>

struct Scanner { CFRuntimeBase base; CFArrayRef results; };
struct Result { CFRuntimeBase base; CFRange range; };
struct Query { CFRuntimeBase base; CFStringRef text; };

static void release_results(CFTypeRef object)
{
    CFArrayRef results = ((DDScannerRef)object)->results;
    if (results)
        CFRelease(results);
}

static void release_text(CFTypeRef object)
{
    CFRelease(((DDScanQueryRef)object)->text);
}

static CFTypeID scanner_id, query_id, result_id;
static pthread_once_t once = PTHREAD_ONCE_INIT;

static void register_types(void)
{
    static const CFRuntimeClass scanner = { .className = "TirolScanner", .finalize = release_results };
    static const CFRuntimeClass query = { .className = "TirolQuery", .finalize = release_text };
    static const CFRuntimeClass result = { .className = "TirolResult" };
    scanner_id = _CFRuntimeRegisterClass(&scanner);
    query_id = _CFRuntimeRegisterClass(&query);
    result_id = _CFRuntimeRegisterClass(&result);
}

static int ready(void)
{
    return !pthread_once(&once, register_types) && scanner_id && query_id && result_id;
}

CFTypeID DDResultGetCFTypeID(void)
{
    return ready() ? result_id : 0;
}

DDScannerRef DDScannerCreate(unsigned type, CFIndex options, CFErrorRef *error)
{
    if (error)
        *error = NULL;
    if (type || options || !ready())
        return NULL;
    DDScannerRef scanner = (DDScannerRef)_CFRuntimeCreateInstance(NULL, scanner_id,
        sizeof(*scanner) - sizeof(CFRuntimeBase), NULL);
    if (scanner)
        scanner->results = NULL;
    return scanner;
}

DDScanQueryRef DDScanQueryCreateFromString(CFAllocatorRef allocator, CFStringRef text, CFRange range)
{
    if (!text || range.location || range.length != CFStringGetLength(text) || !ready())
        return NULL;
    CFStringRef snapshot = CFStringCreateCopy(allocator, text);
    if (!snapshot)
        return NULL;
    DDScanQueryRef query = (DDScanQueryRef)_CFRuntimeCreateInstance(allocator, query_id,
        sizeof(*query) - sizeof(CFRuntimeBase), NULL);
    if (query)
        query->text = snapshot;
    else
        CFRelease(snapshot);
    return query;
}

static int alpha(unsigned c)
{
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z');
}

static int digit(unsigned c) { return c >= '0' && c <= '9'; }

static int boundary(unsigned c)
{
    return c <= ' ' || c == '<' || c == '>' || c == '"' || c == '\'' ||
        c == '(' || c == ')' || c == 0xa0 || c == 0x2028 || c == 0x2029;
}

static int hex_digit(unsigned c)
{
    return digit(c) || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
}

// Only accept a whole token. An unsupported authority must not turn into
// a shorter, misleading hit on the prefix before '@', ':' or a bad label.
static int is_url(const UniChar *s, CFIndex n)
{
    if (n < 10)
        return 0;
    for (int k = 0; k < 4; ++k)
        if ((s[k] | 32) != "http"[k])
            return 0;
    CFIndex i = (s[4] | 32) == 's' ? 5 : 4;
    if (s[i] != ':' || s[i+1] != '/' || s[i+2] != '/')
        return 0;
    i += 3;
    CFIndex host = i, label = i;
    while (i < n && s[i] != '/' && s[i] != '?' && s[i] != '#') {
        unsigned c = s[i];
        if (c == '.') {
            if (i == label || s[i-1] == '-')
                return 0;
            label = i + 1;
        } else if (i - label >= 63 || !(alpha(c) || digit(c) || (c == '-' && i > label)))
            return 0;
        ++i;
    }
    if (i - host > 253 || label == host || i - label < 2)
        return 0;
    for (CFIndex k = label; k < i; ++k)
        if (!alpha(s[k]))
            return 0;
    int fragment = 0;
    for (; i < n; ++i) {
        unsigned c = s[i];
        if (c == '%') {
            if (n - i < 3 || !hex_digit(s[i+1]) || !hex_digit(s[i+2]))
                return 0;
            i += 2;
        } else if (c == '#') {
            if (fragment++)
                return 0;
        } else if (!alpha(c) && !digit(c) && c != '/' && c != '?' && c != '&' &&
            c != '=' && c != '.' && c != '-' && c != '_' && c != '~' && c != '+')
            return 0;
    }
    return 1;
}

static DDResultRef make_result(CFRange range)
{
    DDResultRef result = (DDResultRef)_CFRuntimeCreateInstance(NULL, result_id,
        sizeof(*result) - sizeof(CFRuntimeBase), NULL);
    if (result)
        result->range = range;
    return result;
}

Boolean DDScannerScanQuery(DDScannerRef scanner, DDScanQueryRef query)
{
    if (!scanner || !ready() || CFGetTypeID(scanner) != scanner_id)
        return 0;
    release_results(scanner);
    scanner->results = NULL;
    if (!query || CFGetTypeID(query) != query_id)
        return 0;
    CFMutableArrayRef hits = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks);
    if (!hits)
        return 0;
    CFIndex length = CFStringGetLength(query->text);
    UniChar token[2048];
    for (CFIndex i = 0; i < length;) {
        if (boundary(CFStringGetCharacterAtIndex(query->text, i))) {
            ++i;
            continue;
        }
        CFIndex start = i;
        while (i < length && !boundary(CFStringGetCharacterAtIndex(query->text, i)))
            ++i;
        CFIndex n = i - start;
        if (n > 2048 || n < 10)
            continue;
        CFStringGetCharacters(query->text, CFRangeMake(start, n), token);
        if (token[n-1] == '.' || token[n-1] == ',' || token[n-1] == '!')
            --n;
        if (!is_url(token, n))
            continue;
        DDResultRef result = make_result(CFRangeMake(start, n));
        if (!result) {
            CFRelease(hits);
            return 0;
        }
        CFArrayAppendValue(hits, result);
        CFRelease(result);
    }
    scanner->results = hits;
    return 1;
}

CFArrayRef DDScannerCopyResultsWithOptions(DDScannerRef scanner, CFIndex options)
{
    if (!scanner || !ready() || CFGetTypeID(scanner) != scanner_id ||
        (options != 0 && options != 1) || !scanner->results)
        return NULL;
    // Never mutate a published snapshot, even on a subsequent scan.
    return (CFArrayRef)CFRetain(scanner->results);
}

CFRange DDResultGetRange(DDResultRef result)
{
    if (!result || !ready() || CFGetTypeID(result) != result_id)
        return CFRangeMake(kCFNotFound, 0);
    return result->range;
}
