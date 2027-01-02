// Tirol AX server (U11). Original code, Apache-2.0. See AXServer.h.
#import "AXServer.h"
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

// ------------------------------------------------------------------ output buffer

typedef struct { char **p; size_t *len, *cap; } Buf;

static void put(Buf b, const char *s, size_t n) {
    if (*b.len + n + 1 > *b.cap) {
        size_t c = *b.cap ? *b.cap : 256;
        while (*b.len + n + 1 > c) c *= 2;
        char *q = realloc(*b.p, c);
        if (!q) abort();
        *b.p = q;
        *b.cap = c;
    }
    memcpy(*b.p + *b.len, s, n);
    *b.len += n;
    (*b.p)[*b.len] = 0;
}
static void puts_(Buf b, const char *s) { put(b, s, strlen(s)); }

static void putStr(Buf b, const char *s) {
    put(b, "\"", 1);
    for (const unsigned char *c = (const unsigned char *)s; *c; c++) {
        char esc[8];
        if (*c == '"' || *c == '\\') { esc[0] = '\\'; esc[1] = (char)*c; put(b, esc, 2); }
        else if (*c < 0x20) { snprintf(esc, sizeof esc, "\\u%04x", *c); puts_(b, esc); }
        else put(b, (const char *)c, 1);
    }
    put(b, "\"", 1);
}

// Shortest decimal that reads back to the same double.
static void putNum(Buf b, double d) {
    char s[40];
    if (d == (double)(long long)d && d > -1e15 && d < 1e15) {
        snprintf(s, sizeof s, "%lld", (long long)d);
        puts_(b, s);
        return;
    }
    for (int prec = 1; prec <= 17; prec++) {
        snprintf(s, sizeof s, "%.*g", prec, d);
        if (strtod(s, NULL) == d) break;
    }
    puts_(b, s);
}

// ------------------------------------------------------------------ request parsing
// A flat JSON object with string or integer values. Strings: no escapes
// except \" and \\, at most 255 bytes. Anything else is a bad request.

#define MAX_KEYS 8
#define MAX_STR 256
typedef struct {
    int n;
    char key[MAX_KEYS][32];
    char str[MAX_KEYS][MAX_STR];
    long num[MAX_KEYS];
    char isnum[MAX_KEYS];
} Req;

static const char *ws(const char *p) { while (*p == ' ' || *p == '\t') p++; return p; }

static const char *str(const char *p, char *out, size_t cap) {
    size_t n = 0;
    if (*p++ != '"') return NULL;
    while (*p != '"') {
        if (!*p || (unsigned char)*p < 0x20) return NULL;
        if (*p == '\\') {
            p++;
            if (*p != '"' && *p != '\\') return NULL;
        }
        if (n + 1 >= cap) return NULL;
        out[n++] = *p++;
    }
    out[n] = 0;
    return p + 1;
}

static int parse(const char *line, Req *r) {
    const char *p = ws(line);
    memset(r, 0, sizeof *r);
    if (*p++ != '{') return -1;
    p = ws(p);
    if (*p == '}') return *ws(p + 1) ? -1 : 0;
    for (;;) {
        if (r->n == MAX_KEYS) return -1;
        if (!(p = str(ws(p), r->key[r->n], sizeof r->key[0]))) return -1;
        p = ws(p);
        if (*p++ != ':') return -1;
        p = ws(p);
        if (*p == '"') {
            if (!(p = str(p, r->str[r->n], MAX_STR))) return -1;
        } else {
            char *end;
            errno = 0;
            long v = strtol(p, &end, 10);
            if (end == p || errno) return -1;
            r->num[r->n] = v;
            r->isnum[r->n] = 1;
            p = end;
        }
        r->n++;
        p = ws(p);
        if (*p == ',') { p++; continue; }
        if (*p++ != '}') return -1;
        return *ws(p) ? -1 : 0;
    }
}

static const char *getStr(const Req *r, const char *k) {
    for (int i = 0; i < r->n; i++)
        if (!r->isnum[i] && !strcmp(r->key[i], k)) return r->str[i];
    return NULL;
}
static int getNum(const Req *r, const char *k, long *v) {
    for (int i = 0; i < r->n; i++)
        if (r->isnum[i] && !strcmp(r->key[i], k)) { *v = r->num[i]; return 1; }
    return 0;
}

// ------------------------------------------------------------------ tree

static id copyAttr(AXUIElementRef el, CFStringRef name) {
    CFTypeRef v = 0;
    if (AXUIElementCopyAttributeValue(el, name, &v) != kAXErrorSuccess) return nil;
    return (id)v; // +1
}

// NSNumber booleans print as JSON true/false, like the Mac probe's output.
@interface NSObject (TirolAXBool)
- (BOOL)isBoolean;
- (const char *)objCType;
@end
static BOOL isBool(id v) {
    if ([v respondsToSelector:@selector(isBoolean)]) return [v isBoolean]; // test Foundation
    return [v respondsToSelector:@selector(objCType)] && [v objCType][0] == 'c';
}

static void putPlain(Buf b, const char *key, id v, int *first) {
    if (!v) return;
    BOOL isStr = [v isKindOfClass:[NSString class]], isNum = [v isKindOfClass:[NSNumber class]];
    if (!isStr && !isNum) return; // elements, AXValues: not part of the observation
    puts_(b, *first ? "" : ",");
    *first = 0;
    putStr(b, key);
    put(b, ":", 1);
    if (isStr) putStr(b, [v UTF8String]);
    else if (isBool(v)) puts_(b, [v boolValue] ? "true" : "false");
    else putNum(b, [v doubleValue]);
}

static int node(Buf b, AXUIElementRef el, int depth, int *budget) {
    static const char *const keys[][2] = {
        {"role", "AXRole"}, {"subrole", "AXSubrole"}, {"identifier", "AXIdentifier"},
        {"title", "AXTitle"}, {"description", "AXDescription"}, {"enabled", "AXEnabled"},
        {"focused", "AXFocused"}, {"value", "AXValue"},
    };
    if (depth > 40 || --(*budget) < 0) return -1;
    int first = 1;
    put(b, "{", 1);
    for (unsigned i = 0; i < sizeof keys / sizeof keys[0]; i++) {
        id v = copyAttr(el, TIROL_AXSTR(keys[i][1]));
        putPlain(b, keys[i][0], v, &first);
        [v release];
    }
    id pos = copyAttr(el, kAXPositionAttribute), size = copyAttr(el, kAXSizeAttribute);
    CGPoint pt;
    CGSize sz;
    if (pos && size && AXValueGetValue((AXValueRef)pos, kAXValueTypeCGPoint, &pt) &&
        AXValueGetValue((AXValueRef)size, kAXValueTypeCGSize, &sz)) {
        puts_(b, first ? "\"frame\":[" : ",\"frame\":[");
        first = 0;
        putNum(b, pt.x); put(b, ",", 1); putNum(b, pt.y); put(b, ",", 1);
        putNum(b, sz.width); put(b, ",", 1); putNum(b, sz.height); put(b, "]", 1);
    }
    [pos release];
    [size release];
    NSArray *kids = copyAttr(el, kAXChildrenAttribute);
    int rc = 0;
    if ([kids count]) {
        puts_(b, first ? "\"children\":[" : ",\"children\":[");
        for (NSUInteger i = 0; i < [kids count] && !rc; i++) {
            if (i) put(b, ",", 1);
            rc = node(b, (AXUIElementRef)[kids objectAtIndex:i], depth + 1, budget);
        }
        put(b, "]", 1);
    }
    [kids release];
    put(b, "}", 1);
    return rc;
}

static void fail(Buf b, const char *why) {
    puts_(b, "{\"ok\":false,\"error\":");
    putStr(b, why);
    puts_(b, "}\n");
}

static void opAX(Buf b, pid_t pid) {
    AXUIElementRef app = AXUIElementCreateApplication(pid);
    NSArray *wins = copyAttr(app, kAXWindowsAttribute);
    CFRelease(app);
    if (!wins) return fail(b, "no such application");
    size_t mark = *b.len;
    int budget = 5000, rc = 0;
    puts_(b, "{\"ok\":true,\"windows\":[");
    for (NSUInteger i = 0; i < [wins count] && !rc; i++) {
        if (i) put(b, ",", 1);
        rc = node(b, (AXUIElementRef)[wins objectAtIndex:i], 0, &budget);
    }
    [wins release];
    if (rc) {
        *b.len = mark;
        (*b.p)[mark] = 0;
        return fail(b, "accessibility tree over 5000 nodes or 40 levels");
    }
    puts_(b, "]}\n");
}

// Child of el matching one path segment; +1, or NULL.
static AXUIElementRef step(AXUIElementRef el, CFStringRef list, const char *seg, size_t n) {
    NSArray *kids = copyAttr(el, list);
    AXUIElementRef hit = 0;
    if (n > 1 && seg[0] == '#') {
        char *end;
        unsigned long i = strtoul(seg + 1, &end, 10);
        if (end == seg + n && i < [kids count]) hit = (AXUIElementRef)[[kids objectAtIndex:i] retain];
    } else {
        for (NSUInteger i = 0; i < [kids count] && !hit; i++) {
            AXUIElementRef k = (AXUIElementRef)[kids objectAtIndex:i];
            NSString *ident = copyAttr(k, kAXIdentifierAttribute);
            if (ident && strlen([ident UTF8String]) == n && !strncmp([ident UTF8String], seg, n))
                hit = (AXUIElementRef)[(id)k retain];
            [ident release];
        }
    }
    [kids release];
    return hit;
}

static void opPress(Buf b, pid_t pid, const char *path) {
    AXUIElementRef el = AXUIElementCreateApplication(pid);
    CFStringRef list = kAXWindowsAttribute;
    for (const char *s = path; el;) {
        const char *e = strchr(s, '/');
        size_t n = e ? (size_t)(e - s) : strlen(s);
        AXUIElementRef next = n ? step(el, list, s, n) : 0;
        CFRelease(el);
        el = next;
        list = kAXChildrenAttribute;
        if (!e) break;
        s = e + 1;
    }
    if (!el) return fail(b, "no element at path");
    AXError err = AXUIElementPerformAction(el, kAXPressAction);
    CFRelease(el);
    if (err == kAXErrorActionUnsupported) return fail(b, "element has no press action");
    if (err) return fail(b, "press could not complete");
    puts_(b, "{\"ok\":true}\n");
}

int TirolAXHandle(const char *line, char **out, size_t *outlen, size_t *outcap) {
    Buf b = {out, outlen, outcap};
    Req r;
    long pid = 0;
    if (parse(line, &r)) { fail(b, "bad request"); return 0; }
    const char *op = getStr(&r, "op");
    if (!op) { fail(b, "bad request"); return 0; }
    if (!strcmp(op, "hello")) puts_(b, "{\"ok\":true,\"server\":\"tirol-ax\",\"v\":0}\n");
    else if (!strcmp(op, "quit")) { puts_(b, "{\"ok\":true}\n"); return 1; }
    else if (!strcmp(op, "ax") && getNum(&r, "pid", &pid)) opAX(b, (pid_t)pid);
    else if (!strcmp(op, "press") && getNum(&r, "pid", &pid) && getStr(&r, "path"))
        opPress(b, (pid_t)pid, getStr(&r, "path"));
    else fail(b, "unknown op or missing field");
    return 0;
}

// Optional: drains autoreleased objects between requests until the server
// runs inside a real Foundation @autoreleasepool.
extern void TirolAXAfterRequest(void) __attribute__((weak));

#define MAX_LINE 1024
int TirolAXServe(int in_fd, int out_fd) {
    char line[MAX_LINE + 1];
    size_t n = 0;
    for (;;) {
        char c;
        ssize_t k = read(in_fd, &c, 1);
        if (k < 0 && errno == EINTR) continue;
        if (k < 0) return 1;
        if (k == 0) return 0;
        if (c != '\n') {
            if (n < MAX_LINE) line[n] = c;
            n++;
            continue;
        }
        if (n && n <= MAX_LINE && line[n - 1] == '\r') n--;
        char *out = NULL;
        size_t olen = 0, ocap = 0;
        int quit = 0;
        if (n > MAX_LINE) {
            Buf b = {&out, &olen, &ocap};
            fail(b, "request over 1024 bytes");
        } else {
            line[n] = 0;
            quit = TirolAXHandle(line, &out, &olen, &ocap);
        }
        n = 0;
        for (size_t off = 0; off < olen;) {
            ssize_t w = write(out_fd, out + off, olen - off);
            if (w < 0 && errno == EINTR) continue;
            if (w <= 0) { free(out); return 1; }
            off += (size_t)w;
        }
        free(out);
        if (TirolAXAfterRequest) TirolAXAfterRequest();
        if (quit) return 0;
    }
}
