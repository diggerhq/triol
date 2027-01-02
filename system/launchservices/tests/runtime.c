#include "../bundle.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>
#include "views.h"

static Status resolve(const char *s, Target *t) {
    t->original = s;
    if (!strncmp(s, "file:///", 8)) t->file = s+7;
    else if (!strncmp(s, "file:", 5)) return UNSUPPORTED;
    else if (!strchr(s, ':')) t->file = s;
    return OK;
}

static Status record(const Bundle *b, const Target *t) {
    printf("%s %s\n", b->executable, t ? t->original : "-");
    return OK;
}

static void trap(const char *reason) {
    fprintf(stderr, "T0 UNSUPPORTED 1 %s\n", reason);
}

Workspace *workspace_shared(void) {
    static Workspace w = {.resolve=resolve, .launch=record, .unsupported=trap};
    static Registration apps[sizeof infos / sizeof *infos];
    ls_init(&w.registry);
    for (size_t i = 0; i < sizeof infos / sizeof *infos; ++i)
        assert(register_bundle(&w.registry, &apps[i], infos[i].key, &infos[i]) == OK);
    return &w;
}
