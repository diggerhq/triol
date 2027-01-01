/* Tirol R01 (original) */
#ifndef _TIROL_STDIO_H
#define _TIROL_STDIO_H
#include <sys/types.h>
#include <stdarg.h>
__BEGIN_DECLS
typedef struct __tirol_FILE FILE;
typedef long long fpos_t;
extern FILE *__stdinp, *__stdoutp, *__stderrp;
#define stdin __stdinp
#define stdout __stdoutp
#define stderr __stderrp
#define EOF (-1)
#define BUFSIZ 1024
#define SEEK_SET 0
#define SEEK_CUR 1
#define SEEK_END 2
#define FILENAME_MAX 1024
int printf(const char *, ...) __printflike(1, 2);
int fprintf(FILE *, const char *, ...) __printflike(2, 3);
int sprintf(char *, const char *, ...) __printflike(2, 3);
int snprintf(char *, size_t, const char *, ...) __printflike(3, 4);
int asprintf(char **, const char *, ...) __printflike(2, 3);
int vprintf(const char *, va_list);
int vfprintf(FILE *, const char *, va_list);
int vsprintf(char *, const char *, va_list);
int vsnprintf(char *, size_t, const char *, va_list);
int vasprintf(char **, const char *, va_list);
int dprintf(int, const char *, ...) __printflike(2, 3);
int fputs(const char *, FILE *);
int puts(const char *);
int fputc(int, FILE *);
int putc(int, FILE *);
int putchar(int);
int fflush(FILE *);
int fclose(FILE *);
FILE *fopen(const char *, const char *);
size_t fwrite(const void *, size_t, size_t, FILE *);
size_t fread(void *, size_t, size_t, FILE *);
int fgetc(FILE *); int getc(FILE *); int getchar(void);
char *fgets(char *, int, FILE *);
int ungetc(int, FILE *);
int fseek(FILE *, long, int); long ftell(FILE *); void rewind(FILE *);
int fgetpos(FILE *, fpos_t *); int fsetpos(FILE *, const fpos_t *);
int feof(FILE *); int ferror(FILE *); void clearerr(FILE *);
void perror(const char *);
int remove(const char *); int rename(const char *, const char *);
FILE *tmpfile(void); char *tmpnam(char *);
int setvbuf(FILE *, char *, int, size_t); void setbuf(FILE *, char *);
int scanf(const char *, ...); int fscanf(FILE *, const char *, ...); int sscanf(const char *, const char *, ...);
int vscanf(const char *, va_list); int vfscanf(FILE *, const char *, va_list); int vsscanf(const char *, const char *, va_list);
FILE *freopen(const char *, const char *, FILE *);
#define _IOFBF 0
#define _IOLBF 1
#define _IONBF 2
#define L_tmpnam 1024
#define TMP_MAX 308915776
#define FOPEN_MAX 20
int fileno(FILE *);
__END_DECLS
#endif
