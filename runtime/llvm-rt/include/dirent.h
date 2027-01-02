/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _TIROL_DIRENT_H
#define _TIROL_DIRENT_H
#include <_tirol/types.h>
#include <sys/types.h>
#define __DARWIN_MAXPATHLEN 1024
struct dirent {
  __uint64_t d_ino; __uint64_t d_seekoff; __uint16_t d_reclen; __uint16_t d_namlen;
  __uint8_t d_type; char d_name[__DARWIN_MAXPATHLEN];
};
#define DT_UNKNOWN 0
#define DT_FIFO 1
#define DT_CHR 2
#define DT_DIR 4
#define DT_BLK 6
#define DT_REG 8
#define DT_LNK 10
#define DT_SOCK 12
#define DT_WHT 14
typedef struct _tirol_DIR DIR;
__TIROL_BEGIN
int closedir(DIR *);
DIR *opendir(const char *);
DIR *fdopendir(int);
struct dirent *readdir(DIR *);
int readdir_r(DIR *, struct dirent *, struct dirent **);
void rewinddir(DIR *);
void seekdir(DIR *, long);
long telldir(DIR *);
int dirfd(DIR *);
__TIROL_END
#endif
