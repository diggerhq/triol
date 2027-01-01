/*
 * Stand-in declarations so tools/attrprobe.c can be syntax-checked on Linux
 * (`gcc -fsyntax-only`). Original text: only the names and shapes attrprobe.c uses, with the
 * values src/attr.rs uses. Never linked, never used to build the real probe: on the Mac the
 * system headers are used instead.
 */
#ifndef K05_DARWIN_SHIM_H
#define K05_DARWIN_SHIM_H
#include <stddef.h>
#include <stdint.h>
#include <sys/types.h>

typedef uint32_t attrgroup_t;
struct attrlist {
    unsigned short bitmapcount;
    uint16_t reserved;
    attrgroup_t commonattr, volattr, dirattr, fileattr, forkattr;
};
#define ATTR_BIT_MAP_COUNT 5
#define ATTR_CMN_CRTIME 0x200u
#define ATTR_CMN_MODTIME 0x400u
#define ATTR_CMN_ACCTIME 0x1000u
#define ATTR_CMN_BKUPTIME 0x2000u
#define ATTR_CMN_FNDRINFO 0x4000u
#define ATTR_CMN_ACCESSMASK 0x20000u
#define ATTR_CMN_FLAGS 0x40000u
#define ATTR_CMN_RETURNED_ATTRS 0x80000000u
#define ATTR_VOL_CAPABILITIES 0x20000u
#define ATTR_VOL_INFO 0x80000000u
#define VOL_CAP_FMT_CASE_SENSITIVE 0x100u
#define VOL_CAP_FMT_CASE_PRESERVING 0x200u
#define FSOPT_PACK_INVAL_ATTRS 0x8u
#ifndef ENOATTR
#define ENOATTR 93
#endif

int getattrlist(const char *path, void *al, void *buf, size_t size, unsigned int opts);
int setattrlist(const char *path, void *al, void *buf, size_t size, unsigned int opts);
int getattrlistbulk(int dirfd, void *al, void *buf, size_t size, uint64_t opts);
int clonefile(const char *src, const char *dst, uint32_t flags);
ssize_t getxattr(const char *path, const char *name, void *value, size_t size, uint32_t pos,
                 int opts);
int setxattr(const char *path, const char *name, const void *value, size_t size, uint32_t pos,
             int opts);
ssize_t listxattr(const char *path, char *names, size_t size, int opts);
int removexattr(const char *path, const char *name, int opts);

struct statfs {
    uint32_t f_bsize;
    uint32_t f_flags;
    char f_mntonname[1024];
};
int statfs(const char *path, struct statfs *sf);
#define MNT_LOCAL 0x1000u
#define ST_FLAGS(st) ((void)(st), 0u)
#define SF_MNTON(sf) ((sf).f_mntonname)
#define SF_LOCAL(sf) (((sf).f_flags & MNT_LOCAL) != 0)
#endif
