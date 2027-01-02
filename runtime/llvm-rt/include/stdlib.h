/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _TIROL_STDLIB_H
#define _TIROL_STDLIB_H
#include <_tirol/types.h>
#include <stddef.h>
#include <stdint.h>
__TIROL_BEGIN
typedef struct { int quot; int rem; } div_t;
typedef struct { long quot; long rem; } ldiv_t;
typedef struct { long long quot; long long rem; } lldiv_t;
#define EXIT_FAILURE 1
#define EXIT_SUCCESS 0
#define RAND_MAX 0x7fffffff
extern int __mb_cur_max;
#define MB_CUR_MAX __mb_cur_max
void abort(void) __TIROL_NORETURN;
int abs(int) __attribute__((const));
long labs(long) __attribute__((const));
long long llabs(long long);
div_t div(int, int) __attribute__((const));
ldiv_t ldiv(long, long) __attribute__((const));
lldiv_t lldiv(long long, long long);
int atexit(void (*)(void));
double atof(const char *);
int atoi(const char *);
long atol(const char *);
long long atoll(const char *);
void *bsearch(const void *, const void *, size_t, size_t, int (*)(const void *, const void *));
void *calloc(size_t, size_t);
void *malloc(size_t);
void *realloc(void *, size_t);
void *reallocf(void *, size_t);
void *valloc(size_t);
void *aligned_alloc(size_t, size_t);
int posix_memalign(void **, size_t, size_t);
void free(void *);
void exit(int) __TIROL_NORETURN;
void _Exit(int) __TIROL_NORETURN;
char *getenv(const char *);
int setenv(const char *, const char *, int);
int unsetenv(const char *);
int putenv(char *);
int mblen(const char *, size_t);
size_t mbstowcs(wchar_t *__restrict, const char *__restrict, size_t);
int mbtowc(wchar_t *__restrict, const char *__restrict, size_t);
size_t wcstombs(char *__restrict, const wchar_t *__restrict, size_t);
int wctomb(char *, wchar_t);
void qsort(void *, size_t, size_t, int (*)(const void *, const void *));
int rand(void);
void srand(unsigned);
long random(void);
void srandom(unsigned);
double strtod(const char *__restrict, char **__restrict);
float strtof(const char *__restrict, char **__restrict);
long double strtold(const char *__restrict, char **__restrict);
long strtol(const char *__restrict, char **__restrict, int);
long long strtoll(const char *__restrict, char **__restrict, int);
unsigned long strtoul(const char *__restrict, char **__restrict, int);
unsigned long long strtoull(const char *__restrict, char **__restrict, int);
int system(const char *);
char *realpath(const char *__restrict, char *__restrict);
char *mktemp(char *);
int mkstemp(char *);
char *mkdtemp(char *);
uint32_t arc4random(void);
void arc4random_buf(void *, size_t);
uint32_t arc4random_uniform(uint32_t);
int at_quick_exit(void (*)(void));
void quick_exit(int) __TIROL_NORETURN;
const char *getprogname(void);
__TIROL_END
#endif
