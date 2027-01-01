#ifndef _TIROL_REF_DIRENT_H
#define _TIROL_REF_DIRENT_H
#include <sys/types.h>
struct dirent {
    __tirol_u64 d_ino;
    __tirol_u64 d_seekoff;
    __tirol_u16 d_reclen;
    __tirol_u16 d_namlen;
    __tirol_u8 d_type;
    char d_name[1024];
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
typedef struct __tirol_dir DIR;
DIR *opendir(const char *);
struct dirent *readdir(DIR *);
int closedir(DIR *);
#endif
