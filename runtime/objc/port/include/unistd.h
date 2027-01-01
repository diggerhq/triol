/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_UNISTD_H
#define _TIROL_UNISTD_H
#include <sys/types.h>
__BEGIN_DECLS
#define STDIN_FILENO 0
#define STDOUT_FILENO 1
#define STDERR_FILENO 2
#define R_OK 4
#define W_OK 2
#define X_OK 1
#define F_OK 0
ssize_t read(int, void *, size_t);
ssize_t write(int, const void *, size_t);
int close(int);
ssize_t pread(int, void *, size_t, off_t);
int ftruncate(int, off_t);
int fsync(int);
pid_t getpid(void);
uid_t getuid(void); uid_t geteuid(void); gid_t getgid(void); gid_t getegid(void);
int issetugid(void);
int access(const char *, int);
off_t lseek(int, off_t, int);
int isatty(int);
int getpagesize(void);
long sysconf(int);
unsigned int sleep(unsigned int);
int usleep(useconds_t);
void _exit(int) __dead2;
__END_DECLS
#endif
