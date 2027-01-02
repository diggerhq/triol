// Test double for exercising the caller and grader only. Single call sequence.
// Strings are bounded UTF-8 buffers. The plist surrogate is an array snapshot,
// with neither XML nor CF ownership semantics.
#include "api.h"
extern long write(int, const void *, unsigned long);
static __typeof__(&write) volatile const emit = write;
const CFArrayCallBacks kCFTypeArrayCallBacks = {0};

typedef struct { long count; const char *items[2]; } Pair;
static Pair original, snapshot, decoded;
static char strings[3][96], formatted[96];
static unsigned used;

CFStringRef CFStringCreateWithCString(const void *a, const char *s, unsigned enc) {
    if (used == 3 || (enc != kCFStringEncodingUTF8 && enc != 0x201)) return 0;
    char *out = strings[used++];
    int n = 0;
    while (*s) {
        unsigned char b = *s++;
        if (n > 93) return 0;
        if (enc == 0x201 && b >= 128) {
            out[n++] = 0xc0 | (b >> 6);
            b = 0x80 | (b & 63);
        }
        out[n++] = b;
    }
    return out;
}

CFMutableArrayRef CFArrayCreateMutable(const void *a, long cap, const CFArrayCallBacks *cb) {
    return cb == &kCFTypeArrayCallBacks ? &original : 0;
}
void CFArrayAppendValue(void *p, const void *item) {
    Pair *v = p;
    if (v->count < 2) v->items[v->count++] = item;
}
long CFArrayGetCount(const void *p) { return ((const Pair *)p)->count; }
const void *CFArrayGetValueAtIndex(const void *p, long i) {
    const Pair *v = p;
    return i >= 0 && i < v->count ? v->items[i] : 0;
}
CFDataRef CFPropertyListCreateData(const void *a, const void *v, long kind,
                                   unsigned long flags, void *err) {
    if (kind != kCFPropertyListXMLFormat_v1_0) return 0;
    snapshot = *(const Pair *)v;
    return &snapshot;
}
CFPropertyListRef CFPropertyListCreateWithData(const void *a, CFDataRef data,
                                               unsigned long flags, long *kind, void *err) {
    if (data != &snapshot) return 0;
    *kind = kCFPropertyListXMLFormat_v1_0;
    decoded = snapshot;
    return &decoded;
}
unsigned char CFEqual(const void *a, const void *b) {
    const Pair *x = a, *y = b;
    return x->count == y->count && x->items[0] == y->items[0] && x->items[1] == y->items[1];
}
CFStringRef CFStringCreateWithFormat(const void *a, const void *opts, CFStringRef fmt, ...) {
    __builtin_va_list args;
    __builtin_va_start(args, fmt);
    unsigned n = 0;
    for (const char *p = fmt; *p; ++p) {
        if (n >= sizeof formatted - 1) return 0;
        if (*p != '%') formatted[n++] = *p;
        else if (*++p == '@') {
            const char *s = __builtin_va_arg(args, CFStringRef);
            while (*s) {
                if (n >= sizeof formatted - 1) return 0;
                formatted[n++] = *s++;
            }
        } else if (*p == 'l' && *++p == 'd') {
            long value = __builtin_va_arg(args, long);
            if (value < 0 || value > 9) return 0;
            formatted[n++] = '0' + value;
        } else return 0;
    }
    __builtin_va_end(args);
    return formatted;
}
unsigned char CFStringGetCString(CFStringRef str, char *out, long size, unsigned enc) {
    const char *s = str;
    if (enc != kCFStringEncodingUTF8) return 0;
    while (size-- > 0) if (!(*out++ = *s++)) return 1;
    return 0;
}
void CFShow(CFTypeRef str) {
    const char *s = str;
    long n = 0;
    while (s[n]) ++n;
    emit(2, s, n);
    emit(2, "\n", 1);
}
void CFRelease(CFTypeRef obj) {}
