/* Original black-box probe for the public open(2) O_SYMLINK behavior on Darwin:
 * opening a symlink with O_SYMLINK, with and without O_CREAT, opens the link itself.
 * Written from the open(2) and fcntl(2) manual descriptions, not from any test source.
 * Hosts without O_SYMLINK or F_GETPATH report "unsupported" and exit 77. */
#include <fcntl.h>
#include <limits.h>
#include <sys/stat.h>
#include "common.h"

int main(void) {
#if defined(O_SYMLINK) && defined(F_GETPATH)
    char a[PATH_MAX], b[PATH_MAX];
    int fd = open("target", O_CREAT | O_RDWR, 0644);
    out_err("create", fd < 0 ? -1 : 0, errno);
    if (fd < 0) return 1;
    close(fd);
    long r = symlink("target", "link");
    out_err("symlink", r, errno);
    fd = open("link", O_SYMLINK);
    out_err("opensymlink", fd < 0 ? -1 : 0, errno);
    if (fd < 0) return 1;
    r = fcntl(fd, F_GETPATH, a);
    out_err("getpath", r < 0 ? -1 : 0, errno);
    struct stat st;
    r = fstat(fd, &st);
    out(1, "islink "); out_num(1, r == 0 && S_ISLNK(st.st_mode)); out(1, "\n");
    close(fd);
    fd = open("link", O_SYMLINK | O_CREAT, 0644);
    out_err("opensymlinkcreat", fd < 0 ? -1 : 0, errno);
    if (fd < 0) return 1;
    r = fcntl(fd, F_GETPATH, b);
    close(fd);
    int same = r == 0 && strcmp(a, b) == 0;
    const char *tail = strrchr(a, '/');
    out(1, "samepath "); out_num(1, same); out(1, " tail "); out(1, tail ? tail + 1 : a); out(1, "\n");
    return same ? 0 : 1;
#else
    out(1, "unsupported O_SYMLINK F_GETPATH\n");
    return 77;
#endif
}
