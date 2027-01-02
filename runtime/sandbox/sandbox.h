#ifndef TIROL_SANDBOX_H
#define TIROL_SANDBOX_H
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct {
    const char **params;
    size_t size, available;
} *sandbox_params_t;

typedef struct {
    char *builtin;
    unsigned char *data;
    size_t size;
} *sandbox_profile_t;

sandbox_params_t sandbox_create_params(void);
int sandbox_set_param(sandbox_params_t, const char *, const char *);
void sandbox_free_params(sandbox_params_t);
sandbox_profile_t sandbox_compile_string(const char *, sandbox_params_t, char **);
sandbox_profile_t sandbox_compile_file(const char *, sandbox_params_t, char **);
void sandbox_free_profile(sandbox_profile_t);
int sandbox_apply(sandbox_profile_t);
#ifdef __cplusplus
}
#endif
#endif
