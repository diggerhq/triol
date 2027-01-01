/* Test-only stand-in (R04): Darwin errno is reached through __error(). Values are Darwin's. */
#ifndef TIROL_SHIM_ERRNO_H
#define TIROL_SHIM_ERRNO_H
#ifdef __cplusplus
extern "C" int *__error(void);
#else
extern int *__error(void);
#endif
#define errno (*__error())
#define EPERM 1
#define ENOENT 2
#define ESRCH 3
#define EINTR 4
#define EIO 5
#define EBADF 9
#define ENOMEM 12
#define EACCES 13
#define EBUSY 16
#define EEXIST 17
#define EINVAL 22
#define ERANGE 34
#define EDOM 33
#define EAGAIN 35
#define EDEADLK 11
#define ETIMEDOUT 60
#define EOVERFLOW 84
#define EILSEQ 92
#define ENOTSUP 45
#define EOPNOTSUPP 102
#endif
