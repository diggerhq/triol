#ifndef TIROL_SHIM_UNISTD_H
#define TIROL_SHIM_UNISTD_H
#include <_tirol_types.h>
#define F_OK 0
#define R_OK 4
#define W_OK 2
#define X_OK 1
__TIROL_BEGIN
int access(const char *, int);
int close(int);
ssize_t read(int, void *, size_t);
ssize_t write(int, const void *, size_t);
off_t lseek(int, off_t, int);
pid_t getpid(void);
char *getcwd(char *, size_t);
ssize_t readlink(const char *, char *, size_t);
int isatty(int);
long sysconf(int);
int usleep(useconds_t);
unsigned sleep(unsigned);
__TIROL_END
#endif
