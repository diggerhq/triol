/* Original probe: file effects inside the case directory. */
#include <fcntl.h>
#include <sys/stat.h>
#include "common.h"

int main(void) {
    int fd = open("created.txt", O_WRONLY | O_CREAT | O_EXCL, 0644);
    out_err("create", fd, errno);
    if (fd < 0) return 1;
    out(fd, "made by probe\n");
    close(fd);
    errno = 0;
    long r = open("created.txt", O_WRONLY | O_CREAT | O_EXCL, 0644);
    out_err("createagain", r, errno);
    r = unlink("remove.me");
    out_err("unlink", r, errno);
    errno = 0;
    r = unlink("remove.me");
    out_err("unlinkagain", r, errno);
    r = mkdir("made", 0755);
    out_err("mkdir", r, errno);
    fd = open("keep.txt", O_WRONLY | O_APPEND);
    out_err("openkeep", fd < 0 ? -1 : 0, errno);
    if (fd >= 0) { out(fd, "appended\n"); close(fd); }
    return 0;
}
