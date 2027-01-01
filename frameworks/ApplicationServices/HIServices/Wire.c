/* U21 wire v0 helpers. Original code. Bounded buffers, no libc. */
#include "Internal.h"

int StrLen(const char *s)
{
    int n = 0;
    while (s[n])
        n++;
    return n;
}

int StrEq(const char *a, const char *b)
{
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

void StrCopy(char *dst, const char *src, int max)
{
    int i = 0;
    for (; i + 1 < max && src[i]; i++)
        dst[i] = src[i];
    if (max > 0)
        dst[i] = 0;
}

int CString(CFStringRef s, char *out, int max)
{
    if (!s || CFGetTypeID(s) != CFStringGetTypeID())
        return 0;
    return CFStringGetCString(s, out, max, kCFStringEncodingUTF8) ? 1 : 0;
}

CFStringRef MakeString(const char *s)
{
    return CFStringCreateWithBytes(kCFAllocatorDefault, (const uint8_t *)s,
                                   StrLen(s), kCFStringEncodingUTF8, 0);
}

void WireOpen(WireConn *c, int handle)
{
    c->handle = handle;
    c->len = 0;
}

void WireClose(WireConn *c)
{
    if (c->handle >= 0)
        HIPortClose(c->handle);
    c->handle = -1;
    c->len = 0;
}

int WireTake(WireConn *c, char out[WireMaxLine])
{
    for (int i = 0; i < c->len; i++) {
        if (c->buf[i] != '\n')
            continue;
        for (int j = 0; j < i; j++)
            out[j] = c->buf[j];
        out[i] = 0;
        int rest = c->len - i - 1;
        for (int j = 0; j < rest; j++)
            c->buf[j] = c->buf[i + 1 + j];
        c->len = rest;
        return 1;
    }
    if (c->len == WireMaxLine) {
        WireClose(c);
        return -1;
    }
    return 0;
}

int WireFill(WireConn *c)
{
    if (c->handle < 0 || c->len >= WireMaxLine)
        return 0;
    long n = HIPortRead(c->handle, c->buf + c->len,
                        (unsigned long)(WireMaxLine - c->len));
    if (n <= 0)
        return 0;
    c->len += (int)n;
    return 1;
}

int WireNext(WireConn *c, char out[WireMaxLine], int timeoutMs)
{
    for (;;) {
        int r = WireTake(c, out);
        if (r)
            return r;
        if (c->handle < 0)
            return -1;
        if (HIPortWait(&c->handle, 1, timeoutMs) < 0)
            return 0;
        if (!WireFill(c)) {
            WireClose(c);
            return -1;
        }
    }
}

int WireSend(WireConn *c, WireLine *l)
{
    if (c->handle < 0 || l->overflow || l->n + 1 > WireMaxLine)
        return 0;
    l->b[l->n] = '\n';
    long w = HIPortWrite(c->handle, l->b, (unsigned long)l->n + 1);
    return w == l->n + 1;
}

void LineChar(WireLine *l, char ch)
{
    if (l->n + 2 > WireMaxLine) /* keep room for LF */
        l->overflow = 1;
    else
        l->b[l->n++] = ch;
}

void LineStart(WireLine *l, const char *op)
{
    l->n = 0;
    l->overflow = 0;
    LineChar(l, 'v');
    LineChar(l, '0');
    LineWord(l, op);
}

void LineWord(WireLine *l, const char *w)
{
    LineChar(l, ' ');
    while (*w)
        LineChar(l, *w++);
}

void LineDecRaw(WireLine *l, long long v)
{
    char t[24];
    int n = 0;
    unsigned long long u = v < 0 ? 0ull - (unsigned long long)v
                                 : (unsigned long long)v;
    do
        t[n++] = (char)('0' + u % 10);
    while ((u /= 10) && n < 23);
    if (v < 0)
        LineChar(l, '-');
    while (n)
        LineChar(l, t[--n]);
}

void LineDec(WireLine *l, long long v)
{
    LineChar(l, ' ');
    LineDecRaw(l, v);
}

static const char hexd[] = "0123456789abcdef";

static void hexnum(WireLine *l, unsigned long long v, int minDigits)
{
    char t[17];
    int n = 0;
    do
        t[n++] = hexd[v & 15];
    while ((v >>= 4) && n < 16);
    while (n < minDigits)
        t[n++] = '0';
    while (n)
        LineChar(l, t[--n]);
}

void LineHexNum(WireLine *l, unsigned long long v)
{
    LineChar(l, ' ');
    hexnum(l, v, 1);
}

void LineHexText(WireLine *l, const char *s, int n)
{
    LineChar(l, ' ');
    LineHexRaw(l, s, n);
}

void LineHexRaw(WireLine *l, const char *s, int n)
{
    if (n == 0)
        LineChar(l, '-');
    for (int i = 0; i < n; i++) {
        LineChar(l, hexd[(unsigned char)s[i] >> 4]);
        LineChar(l, hexd[(unsigned char)s[i] & 15]);
    }
}

void LineEvent(WireLine *l, uint32_t type, uint32_t key, uint64_t flags)
{
    LineWord(l, "t=");
    LineDecRaw(l, type);
    LineWord(l, "k=");
    hexnum(l, key, 2);
    LineWord(l, "f=");
    hexnum(l, flags, 1);
}

int Split(char *line, char *field[WireMaxFields])
{
    int n = 0;
    char *p = line;
    if (!*p)
        return -1;
    for (;;) {
        if (n == WireMaxFields || *p == ' ' || !*p)
            return -1; /* empty field or too many */
        field[n++] = p;
        while (*p && *p != ' ')
            p++;
        if (!*p)
            break;
        *p++ = 0;
    }
    if (!StrEq(field[0], "v0"))
        return -1;
    return n;
}

int ParseDec(const char *s, long long *v)
{
    int neg = *s == '-';
    unsigned long long u = 0;
    if (neg)
        s++;
    if (!*s || StrLen(s) > 18)
        return 0;
    for (; *s; s++) {
        if (*s < '0' || *s > '9')
            return 0;
        u = u * 10 + (unsigned)(*s - '0');
    }
    *v = neg ? -(long long)u : (long long)u;
    return 1;
}

static int nib(char c)
{
    if (c >= '0' && c <= '9')
        return c - '0';
    if (c >= 'a' && c <= 'f')
        return c - 'a' + 10;
    return -1;
}

int ParseHexNum(const char *s, unsigned long long *v)
{
    unsigned long long u = 0;
    if (!*s || StrLen(s) > 16)
        return 0;
    for (; *s; s++) {
        int d = nib(*s);
        if (d < 0)
            return 0;
        u = u << 4 | (unsigned)d;
    }
    *v = u;
    return 1;
}

int ParseHexText(const char *s, char *out, int max)
{
    if (StrEq(s, "-")) {
        out[0] = 0;
        return 0;
    }
    int n = StrLen(s);
    if (n == 0 || n % 2 || n / 2 + 1 > max)
        return -1;
    for (int i = 0; i < n / 2; i++) {
        int hi = nib(s[2 * i]), lo = nib(s[2 * i + 1]);
        if (hi < 0 || lo < 0 || (hi == 0 && lo == 0))
            return -1;
        out[i] = (char)(hi << 4 | lo);
    }
    out[n / 2] = 0;
    return n / 2;
}

int ParseEvent(char **f, uint32_t *type, uint32_t *key, uint64_t *flags)
{
    long long t;
    unsigned long long k, fl;
    if (f[0][0] != 't' || f[0][1] != '=' || !ParseDec(f[0] + 2, &t) ||
        t < 0 || t > 0xFFFFFFFFll)
        return 0;
    if (f[1][0] != 'k' || f[1][1] != '=' || !ParseHexNum(f[1] + 2, &k) ||
        k > 0xFFFF)
        return 0;
    if (f[2][0] != 'f' || f[2][1] != '=' || !ParseHexNum(f[2] + 2, &fl))
        return 0;
    *type = (uint32_t)t;
    *key = (uint32_t)k;
    *flags = fl;
    return 1;
}
