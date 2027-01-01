/* Child program for the NSTask tests. Original, Apache-2.0.
 *   child cat            copy stdin to stdout
 *   child args A B ...   print each argument on its own line
 *   child env NAME       print $NAME or "(unset)"
 *   child pwd            print the working directory
 *   child exit N         exit with status N
 *   child signal N       raise signal N
 *   child stderr TEXT    write TEXT to stderr, "ok" to stdout
 *   child fds            print which of fds 3..63 are open ("none" if none)
 *   child sleep          sleep until killed
 */
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc < 2) return 100;
    const char *m = argv[1];
    if (!strcmp(m, "cat")) {
        char buf[4096];
        ssize_t n;
        while ((n = read(0, buf, sizeof buf)) > 0)
            if (write(1, buf, (size_t)n) != n) return 101;
        return 0;
    }
    if (!strcmp(m, "args")) {
        for (int i = 2; i < argc; i++) printf("%s\n", argv[i]);
        return 0;
    }
    if (!strcmp(m, "env") && argc > 2) {
        const char *v = getenv(argv[2]);
        printf("%s\n", v ? v : "(unset)");
        return 0;
    }
    if (!strcmp(m, "pwd")) {
        char buf[4096];
        printf("%s\n", getcwd(buf, sizeof buf) ? buf : "?");
        return 0;
    }
    if (!strcmp(m, "exit") && argc > 2) return atoi(argv[2]);
    if (!strcmp(m, "signal") && argc > 2) {
        signal(atoi(argv[2]), SIG_DFL);
        raise(atoi(argv[2]));
        return 102;
    }
    if (!strcmp(m, "stderr") && argc > 2) {
        fprintf(stderr, "%s\n", argv[2]);
        printf("ok\n");
        return 0;
    }
    if (!strcmp(m, "fds")) {
        int any = 0;
        for (int fd = 3; fd < 64; fd++)
            if (fcntl(fd, F_GETFD) != -1) { printf("%d\n", fd); any = 1; }
        if (!any) printf("none\n");
        return 0;
    }
    if (!strcmp(m, "sleep")) {
        for (;;) pause();
    }
    return 100;
}
