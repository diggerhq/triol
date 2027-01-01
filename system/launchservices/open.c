#include "ls.h"
#include <string.h>

static Status trap(Workspace *w, const char *reason) {
    w->unsupported(reason);
    return UNSUPPORTED;
}

Status ls_open(Workspace *w, const char *app, const char *item) {
    if (!app && !item) return INVALID;
    const Bundle *b = app ? workspace_application(&w->registry, app) : NULL;
    if (app && !b) return NO_HANDLER;
    Target target = {0};
    if (item) {
        if (!*item) return INVALID;
        Status status = w->resolve(item, &target);
        if (status == UNSUPPORTED) return trap(w, "ls_url");
        if (status != OK) return status;
        if (!b) b = workspace_handler(&w->registry, &target);
    }
    if (!b) return NO_HANDLER;
    Status status = w->launch(b, item ? &target : NULL);
    return status == UNSUPPORTED ? trap(w, "ls_launch") : status;
}

Status workspace_open_url(Workspace *w, const char *url) {
    return ls_open(w, NULL, url);
}

Status open_cli(Workspace *w, int argc, char **argv) {
    const char *app = NULL;
    int i = 1;
    while (i < argc && argv[i][0] == '-') {
        const char *option = argv[i++];
        if (!strcmp(option, "--")) break;
        if (strcmp(option, "-a")) return trap(w, "open_option");
        if (app || i == argc || !*argv[i]) return INVALID;
        app = argv[i++];
    }
    if (i == argc) return ls_open(w, app, NULL);
    for (; i < argc; ++i) {
        Status status = ls_open(w, app, argv[i]);
        if (status != OK) return status;
    }
    return OK;
}
