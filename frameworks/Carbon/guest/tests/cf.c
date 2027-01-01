// Test-only CF object model. The production framework never links this file.
typedef struct { int refs, string; long n; unsigned char data[1500]; } Object;
static Object pool[8];
static int used;
static Object *make(const unsigned char *p, long n, int string) {
    if (used == 8 || n < 0 || n > 1500) return 0;
#ifdef FAIL_DATA
    if (n > 1000) return 0;
#endif
    Object *o = &pool[used++];
    o->refs = 1;
    o->string = string;
    o->n = n;
    for (long i = 0; i < n; ++i) o->data[i] = p[i];
    return o;
}
Object *CFDataCreate(void *a, const unsigned char *p, long n) {
    return a ? 0 : make(p, n, 0);
}
Object *CFStringCreateWithCString(void *a, const char *s, unsigned encoding) {
    long n = 0;
    while (s[n]) ++n;
    return a || encoding != 0x08000100 ? 0 : make((const unsigned char *)s, n, 1);
}
Object *CFRetain(Object *o) { ++o->refs; return o; }
void CFRelease(Object *o) { --o->refs; }
unsigned char CFEqual(Object *a, Object *b) {
    if (a->string != b->string || a->n != b->n) return 0;
    for (long i = 0; i < a->n; ++i) if (a->data[i] != b->data[i]) return 0;
    return 1;
}
int test_refs(Object *o) {
    if (o) return o->refs;
    for (int i = 0; i < used; i++) if (pool[i].refs) return -1;
    return 0;
}
const unsigned char *test_bytes(Object *o, long n) {
    return o && o->n == n && !o->string ? o->data : 0;
}
