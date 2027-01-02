/* Test-only stand-in (R04): arm64 Darwin has only the 64-bit-inode dirent layout. */
#ifndef TIROL_SHIM_DIRENT_H
#define TIROL_SHIM_DIRENT_H
#include <_tirol_types.h>
#include <stdint.h>
struct dirent {
  uint64_t d_ino;
  uint64_t d_seekoff;
  uint16_t d_reclen;
  uint16_t d_namlen;
  uint8_t d_type;
  char d_name[1024];
};
typedef struct __tirol_DIR DIR;
__TIROL_BEGIN
DIR *opendir(const char *);
struct dirent *readdir(DIR *);
int closedir(DIR *);
__TIROL_END
#endif
