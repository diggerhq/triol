// L06-1 stand-ins, only for this single-thread test. Original, Apache-2.0.
typedef __SIZE_TYPE__ size_t;
void *memset(void *dst, int c, size_t n) {
    unsigned char *p = dst;
    while (n--) *p++ = c;
    return dst;
}
void *memmove(void *dst, const void *src, size_t n) {
    unsigned char *d = dst;
    const unsigned char *s = src;
    if ((unsigned long)d > (unsigned long)s) {
        while (n) { --n; d[n] = s[n]; }
    } else {
        while (n--) *d++ = *s++;
    }
    return dst;
}
void *memcpy(void *dst, const void *src, size_t n) { return memmove(dst, src, n); }
int memcmp(const void *a, const void *b, size_t n) {
    const unsigned char *x = a, *y = b;
    for (; n; n--, x++, y++) if (*x != *y) return *x - *y;
    return 0;
}
void *memchr(const void *s, int c, size_t n) {
    const unsigned char *p = s;
    for (; n; n--, p++) if (*p == (unsigned char)c) return (void *)p;
    return 0;
}
void bzero(void *p, size_t n) { memset(p, 0, n); }
int os_unfair_lock_trylock(unsigned *p) { return !__atomic_exchange_n(p, 1, __ATOMIC_ACQUIRE); }
void os_unfair_lock_lock(unsigned *p) {
    if (!os_unfair_lock_trylock(p)) __builtin_trap();
}
void os_unfair_lock_unlock(unsigned *p) {
    if (!__atomic_exchange_n(p, 0, __ATOMIC_RELEASE)) __builtin_trap();
}
