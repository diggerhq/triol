/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _TIROL_UNISTD_H
#define _TIROL_UNISTD_H
#include <_tirol/types.h>
#include <sys/types.h>
#include <stddef.h>
__TIROL_BEGIN
#define STDIN_FILENO 0
#define STDOUT_FILENO 1
#define STDERR_FILENO 2
#define F_OK 0
#define X_OK (1 << 0)
#define W_OK (1 << 1)
#define R_OK (1 << 2)
#define _SC_PAGESIZE 29
#define _SC_PAGE_SIZE _SC_PAGESIZE
#define _SC_NPROCESSORS_CONF 57
#define _SC_NPROCESSORS_ONLN 58
#define _PC_PATH_MAX 5
#define _POSIX_VERSION 200112L
#define _POSIX_THREADS 200112L
#define _POSIX_TIMERS (-1)
#define _POSIX_MONOTONIC_CLOCK (-1)
int access(const char *, int);
int faccessat(int, const char *, int, int);
unsigned alarm(unsigned);
int chdir(const char *);
int close(int);
int dup(int);
int dup2(int, int);
void _exit(int) __TIROL_NORETURN;
char *getcwd(char *, size_t);
pid_t getpid(void);
pid_t getppid(void);
uid_t getuid(void);
int isatty(int);
int link(const char *, const char *);
off_t lseek(int, off_t, int);
long pathconf(const char *, int);
ssize_t read(int, void *, size_t);
ssize_t pread(int, void *, size_t, off_t);
ssize_t readlink(const char *__restrict, char *__restrict, size_t);
ssize_t readlinkat(int, const char *__restrict, char *__restrict, size_t);
int rmdir(const char *);
int symlink(const char *, const char *);
long sysconf(int);
int truncate(const char *, off_t);
int ftruncate(int, off_t);
int unlink(const char *);
int unlinkat(int, const char *, int);
unsigned sleep(unsigned);
int usleep(useconds_t);
ssize_t write(int, const void *, size_t);
ssize_t pwrite(int, const void *, size_t, off_t);
int fsync(int);
int getpagesize(void);
__TIROL_END
#endif
