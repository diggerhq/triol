/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _TIROL_COPYFILE_H
#define _TIROL_COPYFILE_H
#include <_tirol/types.h>
typedef struct _copyfile_state *copyfile_state_t;
typedef __uint32_t copyfile_flags_t;
#define COPYFILE_ACL (1 << 0)
#define COPYFILE_STAT (1 << 1)
#define COPYFILE_XATTR (1 << 2)
#define COPYFILE_DATA (1 << 3)
__TIROL_BEGIN
copyfile_state_t copyfile_state_alloc(void);
int copyfile_state_free(copyfile_state_t);
int fcopyfile(int, int, copyfile_state_t, copyfile_flags_t);
__TIROL_END
#endif
