/* Test-only stand-in for the CoreFoundation surface in tirol_cf.h. Not a
 * CF implementation: strings, two booleans and immortal static objects. */
#include <Carbon/tirol_cf.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { K_STRING = 0x53545231, K_BOOL = 0x424f4f31, K_STATIC = 0x53544131 };
struct obj {
    unsigned kind;
    long refs; /* -1 = immortal */
    const char *cls;
    const void *payload;
    char text[];
};

static struct obj true_obj = {K_BOOL, -1, "CFBoolean", NULL};
static struct obj false_obj = {K_BOOL, -1, "CFBoolean", NULL};
const CFBooleanRef kCFBooleanTrue = (CFBooleanRef)&true_obj;
const CFBooleanRef kCFBooleanFalse = (CFBooleanRef)&false_obj;
long tirol_cf_live; /* strings allocated and not released */

CFTypeRef CFRetain(CFTypeRef cf)
{
    struct obj *o = (struct obj *)cf;
    if (o == NULL) abort(); /* CFRetain(NULL) crashes on a Mac too */
    if (o->refs >= 0) o->refs++;
    return cf;
}

void CFRelease(CFTypeRef cf)
{
    struct obj *o = (struct obj *)cf;
    if (o == NULL || o->refs == 0) abort();
    if (o->refs > 0 && --o->refs == 0) {
        tirol_cf_live--;
        free(o);
    }
}

CFStringRef CFStringCreateWithCString(CFAllocatorRef a, const char *s, CFStringEncoding enc)
{
    (void)a;
    if (s == NULL || enc != kCFStringEncodingUTF8) return NULL;
    size_t n = strlen(s);
    struct obj *o = malloc(sizeof *o + n + 1);
    if (o == NULL) return NULL;
    *o = (struct obj){K_STRING, 1, "CFString", NULL};
    memcpy(o->text, s, n + 1);
    tirol_cf_live++;
    return (CFStringRef)o;
}

unsigned char CFStringGetCString(CFStringRef s, char *buf, CFIndex size, CFStringEncoding enc)
{
    const struct obj *o = (const struct obj *)s;
    if (o == NULL || o->kind != K_STRING || enc != kCFStringEncodingUTF8 || size <= 0) return 0;
    size_t n = strlen(o->text);
    if (n + 1 > (size_t)size) return 0;
    memcpy(buf, o->text, n + 1);
    return 1;
}

unsigned char CFEqual(CFTypeRef a, CFTypeRef b)
{
    const struct obj *x = a, *y = b;
    if (x == y) return 1;
    if (x == NULL || y == NULL || x->kind != y->kind) return 0;
    return x->kind == K_STRING && strcmp(x->text, y->text) == 0;
}

CFTypeRef tirol_cf_static_object(const char *cls, const void *payload)
{
    struct obj *o = malloc(sizeof *o);
    if (o == NULL) abort();
    *o = (struct obj){K_STATIC, -1, cls, payload};
    return o;
}

const void *tirol_cf_static_payload(CFTypeRef cf, const char *cls)
{
    const struct obj *o = cf;
    if (o == NULL || o->kind != K_STATIC || strcmp(o->cls, cls) != 0) return NULL;
    return o->payload;
}
