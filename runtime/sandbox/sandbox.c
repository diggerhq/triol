#include "sandbox.h"

extern void *malloc(size_t);
extern void free(void *);
extern int open(const char *, int, ...);
extern long read(int, void *, size_t);
extern int close(int);
#ifdef __APPLE__
extern int *__error(void);
#define errno (*__error())
#define EINVAL 22
#define ENOMEM 12
#else
#include <errno.h>
#endif

// No kernel policy installer yet. Stop even when the caller ignores errors
// or would retry through another initializer. Never trust cached bytecode.
static _Noreturn void unsupported(void) {
#if defined(__APPLE__) && defined(__arm64__)
    __asm__ volatile("mov x16, #0x5342\n brk #0x4c05" ::: "x16", "memory");
#endif
    __builtin_trap();
}

sandbox_params_t sandbox_create_params(void) {
    sandbox_params_t p = malloc(sizeof *p);
    if (p) {
        p->params = NULL;
        p->size = p->available = 0;
    }
    return p;
}

static char *copy(const char *s) {
    size_t n = 0;
    while (s[n])
        ++n;
    char *out = malloc(n + 1);
    if (out)
        for (size_t i = 0; i <= n; ++i)
            out[i] = s[i];
    return out;
}

// Each handle has one owner. Commit the pair only after both copies succeed.
int sandbox_set_param(sandbox_params_t p, const char *key, const char *value) {
    if (!p || !key || !*key || !value) {
        errno = EINVAL;
        return -1;
    }
    if (!p->available) {
        size_t count = p->size ? p->size : 8;
        if (count > (size_t)-1 / sizeof(char *) / 2) {
            errno = ENOMEM;
            return -1;
        }
        const char **next = malloc((p->size + count) * sizeof *next);
        if (!next)
            return -1;
        for (size_t i = 0; i < p->size; ++i)
            next[i] = p->params[i];
        free(p->params);
        p->params = next;
        p->available = count;
    }
    char *k = copy(key);
    if (!k)
        return -1;
    char *v = copy(value);
    if (!v) {
        free(k);
        return -1;
    }
    p->params[p->size++] = k;
    p->params[p->size++] = v;
    p->available -= 2;
    return 0;
}

void sandbox_free_params(sandbox_params_t p) {
    if (p) {
        for (size_t i = 0; i < p->size; ++i)
            free((void *)p->params[i]);
        free(p->params);
        free(p);
    }
}

// Only the unconditional deny form has a representation. Match the full
// input, including file bytes beyond embedded NULs. No parameter expansion.
static sandbox_profile_t compile(const char *s, size_t n, char **error) {
    const char *tokens[] = {"(", "version", "1", ")", "(", "deny", "default", ")"};
    size_t i = 0;
    for (size_t t = 0; t <= 8; ++t) {
        size_t before = i;
        while (i < n && (s[i] == ' ' || s[i] == '\t' || s[i] == '\n' || s[i] == '\r'))
            ++i;
        if (t == 8)
            break;
        if ((t == 2 || t == 6) && before == i)
            unsupported();
        for (const char *c = tokens[t]; *c; ++c)
            if (i == n || s[i++] != *c)
                unsupported();
    }
    if (i != n)
        unsupported();
    sandbox_profile_t profile = malloc(sizeof *profile + 1);
    if (!profile)
        unsupported();
    profile->builtin = NULL;
    profile->data = (unsigned char *)(profile + 1);
    profile->size = 1;
    profile->data[0] = 0; // Tirol deny-all opcode, never executable
    if (error)
        *error = NULL;
    return profile;
}

enum { MAX_SOURCE = 4096 };

sandbox_profile_t sandbox_compile_string(const char *s, sandbox_params_t params, char **error) {
    (void)params;
    if (!s)
        unsupported();
    size_t n = 0;
    while (n <= MAX_SOURCE && s[n])
        ++n;
    if (n > MAX_SOURCE)
        unsupported();
    return compile(s, n, error);
}

sandbox_profile_t sandbox_compile_file(const char *path, sandbox_params_t params, char **error) {
    (void)params;
    if (!path || !*path)
        unsupported();
    int fd = open(path, 0);
    if (fd < 0)
        unsupported();
    char buf[MAX_SOURCE + 1];
    size_t n = 0;
    while (n < sizeof buf) {
        long got = read(fd, buf + n, sizeof buf - n);
        if (got < 0) {
            close(fd);
            unsupported();
        }
        if (!got)
            break;
        n += (size_t)got;
    }
    if (close(fd) || n > MAX_SOURCE)
        unsupported();
    return compile(buf, n, error);
}

void sandbox_free_profile(sandbox_profile_t profile) {
    free(profile);
}

int sandbox_apply(sandbox_profile_t profile) {
    (void)profile;
    unsupported();
}
