// Original minimal declarations from public CF ABI facts (R03 probe).
typedef const void *CFTypeRef, *CFStringRef, *CFDataRef, *CFPropertyListRef;
typedef void *CFMutableArrayRef;
typedef long CFIndex;
typedef unsigned CFStringEncoding;
typedef struct { long version; void *callbacks[4]; } CFArrayCallBacks;
extern const CFArrayCallBacks kCFTypeArrayCallBacks;
enum { kCFStringEncodingUTF8 = 0x08000100, kCFPropertyListXMLFormat_v1_0 = 100,
       kCFPropertyListImmutable = 0 };
CFStringRef CFStringCreateWithCString(const void *, const char *, unsigned);
CFStringRef CFStringCreateWithFormat(const void *, const void *, CFStringRef, ...);
unsigned char CFStringGetCString(CFStringRef, char *, long, unsigned);
CFMutableArrayRef CFArrayCreateMutable(const void *, long, const CFArrayCallBacks *);
void CFArrayAppendValue(CFMutableArrayRef, const void *);
long CFArrayGetCount(const void *);
const void *CFArrayGetValueAtIndex(const void *, long);
CFDataRef CFPropertyListCreateData(const void *, const void *, long, unsigned long, void *);
CFPropertyListRef CFPropertyListCreateWithData(const void *, CFDataRef, unsigned long, long *, void *);
unsigned char CFEqual(const void *, const void *);
void CFRelease(const void *);
