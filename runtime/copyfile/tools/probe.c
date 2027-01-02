/*
 * L13 reference probe: builds the L13 fixture on a Mac with the real copyfile(3) and
 * removefile(3) and prints one line per check, in the format tests/copyfile.rs prints for
 * Tirol (vectors/tirol.out), so the two compare byte for byte.
 *
 *   cc -O1 -Wall -Wextra -o probe tools/probe.c
 *   rm -rf /private/tmp/l13 && ./probe /private/tmp/l13 > darwin.out
 *
 * Original code (Apache-2.0, see PROVENANCE.json). It includes only the system headers of the
 * machine it is built on. On Linux the declarations come from tools/shim/darwin.h, which
 * exists only so CI can syntax-check this file.
 *
 * Keep the fixture in step with tools/vector.py.
 */
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#ifdef __APPLE__
#include <copyfile.h>
#include <removefile.h>
#include <sys/xattr.h>
#else
#include "shim/darwin.h"
#endif

static char root[900];

static const char *at(const char *rel) {
    static char buf[4][1024];
    static int i;
    i = (i + 1) % 4;
    snprintf(buf[i], sizeof buf[i], "%s/%s", root, rel);
    return buf[i];
}

static const char *ename(int e) {
    switch (e) {
    case 0: return "0";
    case ENOENT: return "ENOENT";
    case EEXIST: return "EEXIST";
    case EINVAL: return "EINVAL";
    case ENOTEMPTY: return "ENOTEMPTY";
    case ENOTSUP: return "ENOTSUP";
    case ECANCELED: return "ECANCELED";
    default: return "EOTHER";
    }
}

static void die(const char *what) {
    fprintf(stderr, "probe: %s: %s\n", what, strerror(errno));
    exit(2);
}

static void put(const char *rel, const char *data, size_t n) {
    int fd = open(at(rel), O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0 || write(fd, data, n) != (ssize_t)n || close(fd) != 0)
        die(rel);
}

static void xset(const char *rel, const char *name, const void *v, size_t n) {
    if (setxattr(at(rel), name, v, n, 0, XATTR_NOFOLLOW) != 0)
        die(name);
}

/* The fixture of tools/vector.py, xattrs set in the same order. */
static void fixture(const char *rel) {
    unsigned char finfo[32] = {'T', 'E', 'X', 'T', 't', 't', 'x', 't'};
    unsigned char rsrc[300];
    static const unsigned char plist[] = {0x62, 0x70, 0x6c, 0x69, 0x73, 0x74, 0x30,
                                          0x30, 0xa1, 0x01, 0x5f, 0x10, 0x10};
    for (int i = 0; i < 300; i++)
        rsrc[i] = (unsigned char)((i * 7 + 3) % 256);
    put(rel, "Tirol copyfile fixture\n", 23);
    xset(rel, "com.example.zeta", "last", 4);
    xset(rel, XATTR_FINDERINFO_NAME, finfo, sizeof finfo);
    xset(rel, "com.example.alpha", "first value", 11);
    xset(rel, "com.example.empty", "", 0);
    xset(rel, XATTR_RESOURCEFORK_NAME, rsrc, sizeof rsrc);
    xset(rel, "com.apple.metadata:kMDItemWhereFroms", plist, sizeof plist);
}

static void hexfile(const char *label, const char *rel) {
    FILE *f = fopen(at(rel), "rb");
    int c;
    if (!f)
        die(rel);
    printf("%s ", label);
    while ((c = fgetc(f)) != EOF)
        printf("%02x", c);
    printf("\n");
    fclose(f);
}

static void result(const char *label, int rc) {
    printf("%s %s\n", label, rc == 0 ? "0" : ename(errno));
}

static const char *kind(const char *rel) {
    struct stat st;
    if (lstat(at(rel), &st) != 0)
        return ename(errno);
    if (S_ISLNK(st.st_mode)) return "lnk";
    if (S_ISDIR(st.st_mode)) return "dir";
    if (S_ISREG(st.st_mode)) return "reg";
    return "other";
}

int main(int argc, char **argv) {
    if (argc != 2 || strlen(argv[1]) >= sizeof root - 64) {
        fprintf(stderr, "usage: probe <empty-dir-to-create>\n");
        return 2;
    }
    snprintf(root, sizeof root, "%s", argv[1]);
    if (mkdir(root, 0755) != 0)
        die(root);

    /* 1. PACK of the fixture: compare with vectors/pack.json expect.hex. */
    fixture("f");
    result("pack_rc", copyfile(at("f"), at("._f"), NULL, COPYFILE_PACK | COPYFILE_XATTR));
    hexfile("pack", "._f");

    /* 2. COPYFILE_EXCL onto an existing file. */
    put("g", "keep me", 7);
    result("excl", copyfile(at("f"), at("g"), NULL, COPYFILE_ALL | COPYFILE_EXCL));
    hexfile("excl_dst", "g");

    /* 3. A full copy packs to the same bytes. */
    result("copy_all", copyfile(at("f"), at("h"), NULL, COPYFILE_ALL));
    result("pack_copy_rc", copyfile(at("h"), at("._h"), NULL, COPYFILE_PACK | COPYFILE_XATTR));
    hexfile("pack_copy", "._h");

    /* 4. PACK without COPYFILE_XATTR. */
    result("pack_noxattr_rc", copyfile(at("f"), at("._n"), NULL, COPYFILE_PACK));
    hexfile("pack_noxattr", "._n");

    /* 5. Recursive copies: with and without NOFOLLOW, a relative link inside. */
    if (mkdir(at("src"), 0755) != 0 || mkdir(at("src/sub"), 0700) != 0)
        die("src");
    put("src/sub/b", "bee", 3);
    if (symlink("sub/b", at("src/link")) != 0)
        die("link");
    result("tree_nofollow",
           copyfile(at("src"), at("dst"), NULL, COPYFILE_RECURSIVE | COPYFILE_ALL | COPYFILE_NOFOLLOW));
    printf("tree_nofollow_link %s\n", kind("dst/link"));
    result("tree_follow", copyfile(at("src"), at("dst2"), NULL, COPYFILE_RECURSIVE | COPYFILE_ALL));
    printf("tree_follow_link %s\n", kind("dst2/link"));

    /* 6. removefile: a directory without RECURSIVE, then with it. */
    result("rm_dir_plain", removefile(at("src"), NULL, 0));
    printf("rm_dir_plain_left %s\n", kind("src/sub/b"));
    result("rm_dir_recursive", removefile(at("src"), NULL, REMOVEFILE_RECURSIVE));
    printf("rm_dir_recursive_left %s\n", kind("src"));
    result("rm_missing", removefile(at("nope"), NULL, REMOVEFILE_RECURSIVE));
    return 0;
}
