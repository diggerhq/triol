/*
 * Stand-in declarations so tools/probe.c can be syntax-checked on Linux
 * (`cc -fsyntax-only`). Original text: only the names probe.c uses, with the values
 * src/flags.rs uses. Never linked, never used to build the real probe: on the Mac the system
 * headers are used instead.
 */
#ifndef L13_DARWIN_SHIM_H
#define L13_DARWIN_SHIM_H
#include <stddef.h>
#include <stdint.h>

typedef void *copyfile_state_t;
typedef uint32_t copyfile_flags_t;
typedef void *removefile_state_t;
typedef uint32_t removefile_flags_t;

#define COPYFILE_ACL (1u << 0)
#define COPYFILE_STAT (1u << 1)
#define COPYFILE_XATTR (1u << 2)
#define COPYFILE_DATA (1u << 3)
#define COPYFILE_ALL (COPYFILE_ACL | COPYFILE_STAT | COPYFILE_XATTR | COPYFILE_DATA)
#define COPYFILE_RECURSIVE (1u << 15)
#define COPYFILE_EXCL (1u << 17)
#define COPYFILE_NOFOLLOW_SRC (1u << 18)
#define COPYFILE_NOFOLLOW_DST (1u << 19)
#define COPYFILE_NOFOLLOW (COPYFILE_NOFOLLOW_SRC | COPYFILE_NOFOLLOW_DST)
#define COPYFILE_PACK (1u << 22)
#define REMOVEFILE_RECURSIVE (1u << 0)
#define XATTR_NOFOLLOW 0x0001
#define XATTR_FINDERINFO_NAME "com.apple.FinderInfo"
#define XATTR_RESOURCEFORK_NAME "com.apple.ResourceFork"
#ifndef ECANCELED
#define ECANCELED 89
#endif

int copyfile(const char *from, const char *to, copyfile_state_t state, copyfile_flags_t flags);
int removefile(const char *path, removefile_state_t state, removefile_flags_t flags);
int setxattr(const char *path, const char *name, const void *value, size_t size,
             uint32_t position, int options);
#endif
