/* Host CoreFoundation stand-in (stub). Single-threaded, malloc-backed. */
#include <CoreFoundation/CoreFoundation.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    CFTypeID type;
    long rc; /* < 0 means immortal */
} Base;

struct __CFString { Base b; CFIndex n; char s[]; };
struct __CFArray { Base b; CFIndex n; const void *v[]; };
struct __CFBoolean { Base b; Boolean v; };

enum { tString = 1, tArray, tBoolean, tFirstCustom };
static struct { const char *name; void (*fin)(CFTypeRef); } types[16];
static CFTypeID nextType = tFirstCustom;

static struct __CFBoolean yes = { { tBoolean, -1 }, 1 };
static struct __CFBoolean no = { { tBoolean, -1 }, 0 };
const CFBooleanRef kCFBooleanTrue = &yes;
const CFBooleanRef kCFBooleanFalse = &no;
const int kCFTypeArrayCallBacks = 0;

static void *mk(CFTypeID t, size_t size)
{
    Base *b = calloc(1, size);
    if (!b)
        abort();
    b->type = t;
    b->rc = 1;
    return b;
}

CFTypeID __U21RegisterType(const char *name, void (*fin)(CFTypeRef))
{
    if (nextType >= sizeof types / sizeof types[0])
        abort();
    types[nextType].name = name;
    types[nextType].fin = fin;
    return nextType++;
}

CFTypeRef __U21CreateInstance(CFTypeID t, CFIndex extra)
{
    if (t < tFirstCustom || t >= nextType || extra < 0)
        abort();
    return mk(t, sizeof(Base) + (size_t)extra);
}

void *__U21InstanceData(CFTypeRef cf)
{
    return (Base *)cf + 1;
}

CFTypeRef CFRetain(CFTypeRef cf)
{
    Base *b = (Base *)cf;
    if (!b)
        abort();
    if (b->rc >= 0)
        b->rc++;
    return cf;
}

void CFRelease(CFTypeRef cf)
{
    Base *b = (Base *)cf;
    if (!b)
        abort();
    if (b->rc < 0 || --b->rc > 0)
        return;
    if (b->type == tArray) {
        const struct __CFArray *a = cf;
        for (CFIndex i = 0; i < a->n; i++)
            CFRelease(a->v[i]);
    } else if (b->type >= tFirstCustom && types[b->type].fin) {
        types[b->type].fin(cf);
    }
    free(b);
}

CFTypeID CFGetTypeID(CFTypeRef cf) { return ((const Base *)cf)->type; }
CFTypeID CFStringGetTypeID(void) { return tString; }
CFTypeID CFArrayGetTypeID(void) { return tArray; }
CFTypeID CFBooleanGetTypeID(void) { return tBoolean; }
Boolean CFBooleanGetValue(CFBooleanRef b) { return b->v; }

Boolean CFEqual(CFTypeRef a, CFTypeRef b)
{
    if (a == b)
        return 1;
    if (CFGetTypeID(a) != tString || CFGetTypeID(b) != tString)
        return 0;
    const struct __CFString *x = a, *y = b;
    return x->n == y->n && memcmp(x->s, y->s, (size_t)x->n) == 0;
}

CFStringRef CFStringCreateWithBytes(CFAllocatorRef al, const uint8_t *bytes,
                                    CFIndex n, CFStringEncoding e, Boolean ext)
{
    (void)al;
    (void)ext;
    if (e != kCFStringEncodingUTF8 || n < 0)
        return NULL;
    struct __CFString *s = mk(tString, sizeof *s + (size_t)n + 1);
    memcpy(s->s, bytes, (size_t)n);
    s->n = n;
    return s;
}

/* Byte length; the stub does not count UTF-16 units. */
CFIndex CFStringGetLength(CFStringRef s) { return s->n; }

Boolean CFStringGetCString(CFStringRef s, char *buf, CFIndex size,
                           CFStringEncoding e)
{
    if (e != kCFStringEncodingUTF8 || size <= s->n)
        return 0;
    memcpy(buf, s->s, (size_t)s->n);
    buf[s->n] = 0;
    return 1;
}

CFArrayRef CFArrayCreate(CFAllocatorRef al, const void **v, CFIndex n,
                         const void *cb)
{
    (void)al;
    (void)cb;
    struct __CFArray *a = mk(tArray, sizeof *a + sizeof(void *) * (size_t)n);
    a->n = n;
    for (CFIndex i = 0; i < n; i++)
        a->v[i] = CFRetain(v[i]);
    return a;
}

CFIndex CFArrayGetCount(CFArrayRef a) { return a->n; }
const void *CFArrayGetValueAtIndex(CFArrayRef a, CFIndex i)
{
    if (i < 0 || i >= a->n)
        abort();
    return a->v[i];
}

CFStringRef __U21ConstantString(const char *c)
{
    static struct __CFString *table[64];
    static int count;
    size_t n = strlen(c);
    for (int i = 0; i < count; i++)
        if ((size_t)table[i]->n == n && memcmp(table[i]->s, c, n) == 0)
            return table[i];
    if (count == 64)
        abort();
    struct __CFString *s = (struct __CFString *)CFStringCreateWithBytes(
        NULL, (const uint8_t *)c, (CFIndex)n, kCFStringEncodingUTF8, 0);
    s->b.rc = -1;
    return table[count++] = s;
}
