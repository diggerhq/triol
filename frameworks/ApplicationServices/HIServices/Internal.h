/* Shared internals of the U21 core. Freestanding: no libc headers. */
#ifndef U21_INTERNAL_H
#define U21_INTERNAL_H

#include "HIServices.h"
#include "Ports.h"

/* Wire v0: ASCII lines, LF, fields split by one space, first field "v0".
 * Strings travel as lower-case hex ("-" when empty). See README. */
enum { WireMaxLine = 1024, WireMaxFields = 12 };

typedef struct {
    int handle; /* -1 when closed */
    int len;
    char buf[WireMaxLine];
} WireConn;

typedef struct {
    char b[WireMaxLine];
    int n;
    int overflow;
} WireLine;

void WireOpen(WireConn *c, int handle);
void WireClose(WireConn *c);
/* Copy one complete buffered line (without LF) into out. 1 if found, 0 if
 * none buffered, -1 if the peer sent an over-long line (connection closed). */
int WireTake(WireConn *c, char out[WireMaxLine]);
/* Read once from the handle into the buffer. 0 on EOF or error. */
int WireFill(WireConn *c);
/* Block up to timeoutMs for one line. 1 ok, 0 timeout, -1 closed. */
int WireNext(WireConn *c, char out[WireMaxLine], int timeoutMs);
int WireSend(WireConn *c, WireLine *l); /* appends LF; 0 on failure */

void LineStart(WireLine *l, const char *op);
void LineWord(WireLine *l, const char *w);
void LineDec(WireLine *l, long long v);
void LineHexNum(WireLine *l, unsigned long long v);
void LineHexText(WireLine *l, const char *s, int n);
void LineChar(WireLine *l, char c);
void LineDecRaw(WireLine *l, long long v); /* no leading space */
void LineHexRaw(WireLine *l, const char *s, int n);
void LineEvent(WireLine *l, uint32_t type, uint32_t key, uint64_t flags);

int Split(char *line, char *field[WireMaxFields]); /* count or -1 */
int ParseDec(const char *s, long long *v);
int ParseHexNum(const char *s, unsigned long long *v);
/* hex text -> NUL-terminated bytes, at most max-1; length or -1 */
int ParseHexText(const char *s, char *out, int max);
/* "t=<dec> k=<hex> f=<hex>" across three fields (X04 record subset) */
int ParseEvent(char **f, uint32_t *type, uint32_t *key, uint64_t *flags);

int StrLen(const char *s);
int StrEq(const char *a, const char *b);
void StrCopy(char *dst, const char *src, int max);
/* CFString -> C string; 0 if not a string or too long */
int CString(CFStringRef s, char *out, int max);
CFStringRef MakeString(const char *s);

/* Events.c hooks for the shared pump */
int EventsHandle(void);
int EventsService(int readable);

/* Trust of the calling process, re-read on every call. */
int SelfTrusted(void);

#endif
