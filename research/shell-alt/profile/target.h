// Original declaration-only subset for import measurement. No ABI/run claim.
#pragma once
#include <stddef.h>
#include <stdarg.h>
#include <stdint.h>
#include <limits.h>
#include <signal.h>
#define PRIdMAX "ld"
#define alloca __builtin_alloca
#define EOF (-1)
#define BUFSIZ 1024
#define PATH_MAX 1024
#define MAXPATHLEN PATH_MAX
#define NAME_MAX 255
#define PIPE_BUF 512
#define _SC_CLK_TCK 3
typedef long ssize_t, time_t;
typedef long long off_t, quad_t;
typedef unsigned uid_t, gid_t, sigset_t;
typedef unsigned short mode_t;
typedef int pid_t, sig_atomic_t;
typedef unsigned long long rlim_t;
typedef unsigned long clock_t;
typedef long jmp_buf[32];
int setjmp(jmp_buf) __attribute__((returns_twice));
_Noreturn void longjmp(jmp_buf, int);
#define SIG_DFL ((void (*)(int))0)
#define SIG_IGN ((void (*)(int))1)
#define SIG_SETMASK 3
struct sigaction { void (*sa_handler)(int); sigset_t sa_mask; int sa_flags; };
int sigaction(int,const struct sigaction *,struct sigaction *);
int sigemptyset(sigset_t *), sigfillset(sigset_t *);
int sigprocmask(int,const sigset_t *,sigset_t *);
int kill(pid_t,int), killpg(pid_t,int);
#define WNOHANG 1
#define WUNTRACED 2
#define WTERMSIG(s) ((s)&127)
#define WIFEXITED(s) (WTERMSIG(s)==0)
#define WIFSTOPPED(s) (WTERMSIG(s)==127)
#define WEXITSTATUS(s) (((s)>>8)&255)
#define WSTOPSIG WEXITSTATUS
#define WCOREDUMP(s) ((s)&128)
pid_t waitpid(pid_t,int *,int);
#define errno (*__error())
int *__error(void);
enum {ENOENT=2,EINTR=4,ENOEXEC=8,EBADF=9,EACCES=13,EEXIST=17,ENOTDIR=20,
      ERANGE=34,EWOULDBLOCK=35,ELOOP=62,ENAMETOOLONG=63};
#define O_RDONLY 0
#define O_WRONLY 1
#define O_RDWR 2
#define O_NONBLOCK 4
#define O_APPEND 8
#define O_CREAT 512
#define O_TRUNC 1024
#define O_EXCL 2048
#define F_DUPFD 0
#define F_SETFD 2
#define F_GETFL 3
#define F_SETFL 4
#define R_OK 4
#define W_OK 2
#define X_OK 1
#define F_OK 0
#define AT_FDCWD -2
#define AT_EACCESS 16
#define SEEK_SET 0
#define SEEK_CUR 1
#define SEEK_END 2
#define S_ISUID 04000
#define S_ISGID 02000
#define S_ISVTX 01000
#define S_IXUSR 0100
#define S_IXGRP 010
#define S_IXOTH 01
#define S_ISREG(m) (((m)&0170000)==0100000)
#define S_ISDIR(m) (((m)&0170000)==0040000)
#define S_ISCHR(m) (((m)&0170000)==0020000)
#define S_ISBLK(m) (((m)&0170000)==0060000)
#define S_ISLNK(m) (((m)&0170000)==0120000)
#define S_ISFIFO(m) (((m)&0170000)==0010000)
#define S_ISSOCK(m) (((m)&0170000)==0140000)
struct stat {
    int st_dev; mode_t st_mode; unsigned short st_nlink;
    unsigned long long st_ino; uid_t st_uid; gid_t st_gid;
    int st_rdev; long atime[2]; time_t st_mtime; long rest[5]; off_t st_size; long tail[6];
};
int stat(const char *,struct stat *), lstat(const char *,struct stat *), fstat(int,struct stat *);
struct dirent { unsigned long long ino, seek; unsigned short len, namlen; unsigned char type; char d_name[1024]; };
typedef struct directory DIR;
DIR *opendir(const char *);
struct dirent *readdir(DIR *);
int closedir(DIR *);
struct passwd { char *name,*pass; uid_t uid; gid_t gid; time_t change; char *class_name,*gecos,*pw_dir; };
struct passwd *getpwnam(const char *);
struct tms { clock_t tms_utime,tms_stime,tms_cutime,tms_cstime; };
clock_t times(struct tms *);
struct timeval { long tv_sec; int tv_usec; };
struct rlimit { rlim_t rlim_cur,rlim_max; };
#define RLIMIT_CPU 0
#define RLIMIT_FSIZE 1
#define RLIMIT_DATA 2
#define RLIMIT_STACK 3
#define RLIMIT_CORE 4
#define RLIMIT_AS 5
#define RLIMIT_MEMLOCK 6
#define RLIMIT_NPROC 7
#define RLIMIT_NOFILE 8
#define RLIM_INFINITY 0x7fffffffffffffffULL
int getrlimit(int,struct rlimit *),setrlimit(int,const struct rlimit *);
int open(const char *,int,...),fcntl(int,int,...),close(int),dup(int),dup2(int,int);
int pipe(int *),isatty(int),chdir(const char *),access(const char *,int),faccessat(int,const char *,int,int);
ssize_t read(int,void *,size_t),write(int,const void *,size_t);
off_t lseek(int,off_t,int);
char *getcwd(char *,size_t);
mode_t umask(mode_t);
long sysconf(int);
pid_t getpid(void),getppid(void),getpgrp(void),fork(void),vfork(void),tcgetpgrp(int);
int setpgid(pid_t,pid_t),tcsetpgrp(int,pid_t),execve(const char *,char *const *,char *const *);
uid_t getuid(void),geteuid(void);
gid_t getgid(void),getegid(void);
_Noreturn void _exit(int),exit(int),abort(void);
void *malloc(size_t),*realloc(void *,size_t),*calloc(size_t,size_t);
void free(void *);
void *bsearch(const void *,const void *,size_t,size_t,int (*)(const void *,const void *));
void qsort(void *,size_t,size_t,int (*)(const void *,const void *));
char *getenv(const char *);
int atoi(const char *);
long strtol(const char *,char **,int);
intmax_t strtoimax(const char *,char **,int);
uintmax_t strtoumax(const char *,char **,int);
double strtod(const char *,char **);
int fnmatch(const char *,const char *,int);
size_t strlen(const char *),strspn(const char *,const char *),strcspn(const char *,const char *);
char *strcpy(char *,const char *),*stpcpy(char *,const char *),*strcat(char *,const char *);
char *strchr(const char *,int),*strrchr(const char *,int),*strstr(const char *,const char *);
char *strerror(int),*strsignal(int),*strdup(const char *);
int strcmp(const char *,const char *),strncmp(const char *,const char *,size_t),strcasecmp(const char *,const char *);
void *memcpy(void *,const void *,size_t),*memmove(void *,const void *,size_t);
void *memset(void *,int,size_t),*memchr(const void *,int,size_t);
int memcmp(const void *,const void *,size_t);
int isalpha(int),isdigit(int),isblank(int),isspace(int),isupper(int),isprint(int),tolower(int),toupper(int);
int snprintf(char *,size_t,const char *,...),vsnprintf(char *,size_t,const char *,va_list);
#define FD_CLOEXEC 1
int isalnum(int),raise(int),sigsuspend(const sigset_t *);
char *strtok(char *,const char *),*strpbrk(const char *,const char *),*stpncpy(char *,const char *,size_t);
void (*signal(int,void (*)(int)))(int);
struct rusage;
pid_t wait3(int *,int,struct rusage *);
