#include "sandbox.h"
#include <assert.h>
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

_Static_assert(sizeof(*((sandbox_profile_t)0)) == 24, "profile layout");
_Static_assert(sizeof(*((sandbox_params_t)0)) == 24, "params layout");

static void blocked(int which, sandbox_profile_t profile, const char *bad) {
    pid_t pid = fork();
    assert(pid >= 0);
    if (!pid) {
        unsigned char bytes[] = {1, 2};
        __typeof__(*profile) cached = {NULL, bytes, sizeof bytes};
        switch (which) {
        case 0: sandbox_apply(profile); break;
        case 1: sandbox_apply(&cached); break;
        case 2: sandbox_apply(NULL); break;
        case 3: sandbox_compile_string("(version 1)(allow default)", NULL, NULL); break;
        case 4: sandbox_compile_string("(version 1)(deny default)(allow file-read*)", NULL, NULL); break;
        case 5: sandbox_compile_file(bad, NULL, NULL); break;
        case 6: sandbox_compile_file("", NULL, NULL); break;
        case 7: sandbox_compile_string("(version1)(deny default)", NULL, NULL); break;
        case 8: sandbox_compile_string(NULL, NULL, NULL); break;
        case 9: sandbox_compile_string("(version 1)(deny default", NULL, NULL); break;
        case 10: sandbox_compile_file("missing-profile.sb", NULL, NULL); break;
        }
        _exit(42); // Any return, even an ignored error, fails the test.
    }
    int status;
    assert(waitpid(pid, &status, 0) == pid);
    assert(WIFSIGNALED(status) && WTERMSIG(status) == SIGILL);
}

int main(int argc, char **argv) {
    assert(argc == 3);
    sandbox_params_t p = sandbox_create_params();
    assert(p && !p->size);
    assert(sandbox_set_param(p, "", "bad") == -1 && errno == EINVAL);
    char value[] = "original";
    for (int i = 0; i < 20; ++i) {
        char key[16];
        snprintf(key, sizeof key, "K%d", i);
        assert(!sandbox_set_param(p, key, value));
    }
    value[0] = 'X';
    assert(p->size == 40 && !strcmp(p->params[0], "K0"));
    assert(!strcmp(p->params[39], "original"));
    char *error = value;
    sandbox_profile_t a = sandbox_compile_string("(version 1)(deny default)", p, &error);
    assert(a && !error && !a->builtin && a->size == 1 && !a->data[0]);
    sandbox_profile_t b = sandbox_compile_file("deny.sb", p, NULL);
    sandbox_free_params(p);
    assert(b && b != a && b->size == a->size && !memcmp(a->data, b->data, a->size));
    for (int i = 0; i <= 10; ++i)
        blocked(i, a, argv[1]);
    blocked(5, b, argv[2]);
    blocked(0, b, NULL);
    sandbox_free_profile(a);
    sandbox_free_profile(b);
    puts("PASS parameter ownership, file/string profiles and 13 terminal controls");
}
