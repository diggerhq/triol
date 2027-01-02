#include "sandbox.h"
int main(int argc, char **argv) {
    sandbox_params_t p = sandbox_create_params();
    if (!p || sandbox_set_param(p, "HOME", "/private"))
        return 1;
    char *error = NULL;
    sandbox_profile_t profile = argc > 1 ? sandbox_compile_file(argv[1], p, &error)
        : sandbox_compile_string("(version 1)(deny default)", p, &error);
    sandbox_free_params(p);
    if (!profile)
        return 2;
    int result = sandbox_apply(profile);
    sandbox_free_profile(profile);
    return result;
}
