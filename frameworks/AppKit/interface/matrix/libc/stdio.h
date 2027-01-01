/* Test-only prototypes for the arm64-apple -ffreestanding syntax column.
 * No SDK or libc exists for that target here; these declare just what the
 * matrix sources call. Never linked, never shipped. */
#ifndef TIROL_MATRIX_STDIO_H
#define TIROL_MATRIX_STDIO_H
#include <stddef.h>
#include <stdarg.h>
typedef struct TirolMatrixFILE FILE;
extern FILE *stderr;
extern FILE *stdout;
int printf(const char *, ...);
int fprintf(FILE *, const char *, ...);
int snprintf(char *, size_t, const char *, ...);
int vfprintf(FILE *, const char *, va_list);
int fputs(const char *, FILE *);
int puts(const char *);
#endif
