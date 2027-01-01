#ifndef _TIROL_REF_STDIO_H
#define _TIROL_REF_STDIO_H
#include <_tirol_ref.h>
typedef __tirol_i64 fpos_t;
struct __sbuf {
    unsigned char *_base;
    int _size;
};
struct __sFILEX;
typedef struct __sFILE {
    unsigned char *_p;
    int _r;
    int _w;
    short _flags;
    short _file;
    struct __sbuf _bf;
    int _lbfsize;
    void *_cookie;
    int (*_close)(void *);
    int (*_read)(void *, char *, int);
    fpos_t (*_seek)(void *, fpos_t, int);
    int (*_write)(void *, const char *, int);
    struct __sbuf _ub;
    struct __sFILEX *_extra;
    int _ur;
    unsigned char _ubuf[3];
    unsigned char _nbuf[1];
    struct __sbuf _lb;
    int _blksize;
    fpos_t _offset;
} FILE;
extern FILE *__stdinp;
extern FILE *__stdoutp;
extern FILE *__stderrp;
#define stdin __stdinp
#define stdout __stdoutp
#define stderr __stderrp
#define __TIROL_EXTSN(sym) __asm("_" #sym "$DARWIN_EXTSN")
FILE *fopen(const char *, const char *) __TIROL_EXTSN(fopen);
FILE *fdopen(int, const char *) __TIROL_EXTSN(fdopen);
FILE *popen(const char *, const char *) __TIROL_EXTSN(popen); /* expectation only; Mac PENDING */
int fputs(const char *, FILE *);
size_t fwrite(const void *, size_t, size_t, FILE *);
int pclose(FILE *);
#endif
