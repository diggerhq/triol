// SPDX-License-Identifier: Apache-2.0
#include "nib.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

typedef struct object {
    struct object *parent, *outlet, *target, *binding;
} object;

typedef struct {
    object owner, button, delegate, window;
    int menu, initialized, connections, wakes, reads;
} graph;

static void *allocate(void *ctx, const char *class_name) {
    graph *g = ctx;
    if (!strcmp(class_name, g->menu ? "NSMenuItem" : "NSButton")) return &g->button;
    if (!strcmp(class_name, "Delegate")) return &g->delegate;
    if (!strcmp(class_name, g->menu ? "NSMenu" : "NSWindow")) return &g->window;
    return NULL;
}

static int initialize(void *ctx, void *obj, void *parent, const tc_value *record,
                      const tc_value *pool, void *const *instances) {
    graph *g = ctx;
    assert(tc_dict_get_cstr(record, "$class"));
    assert(tc_type_of(pool) == TC_ARRAY && !instances[0]);
    ((object *)obj)->parent = parent;
    g->initialized++;
    return 1;
}

static int connect(void *ctx, nib_kind kind, void *source, void *target,
                   const char *label, const char *path) {
    graph *g = ctx;
    assert(g->initialized == 3 && !g->wakes);
    object *obj = source;
    switch (kind) {
    case NIB_OUTLET:
        assert(!strcmp(label, g->menu ? "mainMenu" : "window") && !path);
        obj->outlet = target;
        break;
    case NIB_ACTION:
        assert(!strcmp(label, "show:") && !path);
        obj->target = target;
        break;
    case NIB_BINDING_PLACEHOLDER:
        assert(!strcmp(label, "enabled") && !strcmp(path, "ready"));
        obj->binding = target;
        break;
    }
    g->connections++;
    return 1;
}

static void awake(void *ctx, void *obj) {
    graph *g = ctx;
    object *expected[] = { &g->button, &g->delegate, &g->window, &g->owner };
    assert(g->wakes < 4 && obj == expected[g->wakes]);
    assert(g->connections == 3 && g->owner.outlet == &g->window);
    assert(g->button.parent == &g->window && g->window.parent == &g->owner);
    assert(g->delegate.parent == &g->owner && g->button.target == (g->menu ? NULL : &g->delegate));
    assert(g->button.binding == &g->delegate);
    g->wakes++;
}

static const uint8_t *read_file(const char *file, size_t *n) {
    static uint8_t data[65536];
    FILE *f = fopen(file, "rb");
    assert(f);
    *n = fread(data, 1, sizeof data, f);
    assert(feof(f) && !ferror(f));
    fclose(f);
    return data;
}

static const uint8_t *resource(void *ctx, const char *stem, size_t *n) {
    ((graph *)ctx)->reads++;
    if (!strcmp(stem, "Window")) return read_file("Window.nib", n);
    assert(!strcmp(stem, "Missing"));
    return read_file("Missing.nib", n);
}

static int traps;
static void unsupported(const char *what) {
    assert(!strcmp(what, "nib_connector"));
    traps++;
}

int main(void) {
    graph g = {0};
    nib_runtime rt = { &g, &g.owner, allocate, initialize, connect, awake };
    tc_error err;
    size_t n;
    const uint8_t *data = read_file("Window.nib", &n);
    assert(nib_load(data, n, &rt, &err) == TC_OK && g.wakes == 4);
    puts("PASS owner.window, button.parent, action, binding, awake order");
    g = (graph){ .menu = 1 };
    data = read_file("MainMenu.nib", &n);
    assert(nib_load(data, n, &rt, &err) == TC_OK && g.wakes == 4);
    puts("PASS mainMenu outlet and first-responder action");
    g = (graph){0};
    assert(nib_load(data, n - 1, &rt, &err) != TC_OK);
    data = read_file("Broken.nib", &n);
    assert(nib_load(data, n, &rt, &err) == TC_ERR_CODER_READ_CORRUPT);
    tc_set_unsupported_hook(unsupported);
    data = read_file("Unsupported.nib", &n);
    assert(nib_load(data, n, &rt, &err) == TC_ERR_UNSUPPORTED && traps == 1);
    assert(!g.initialized && !g.connections && !g.wakes);
    puts("PASS truncation, dangling UID, unsupported connector hook");
    data = read_file("Info.plist", &n);
    assert(storyboard_load(data, n, "escape", resource, &rt, &err) == TC_ERR_CODER_READ_CORRUPT);
    assert(storyboard_load(data, n, "unknown", resource, &rt, &err) == TC_ERR_CODER_VALUE_NOT_FOUND);
    assert(!g.reads);
    assert(storyboard_load(data, n, "other", resource, &rt, &err) == TC_ERR_CODER_INVALID_VALUE);
    assert(!strcmp(err.message, "NSInvalidUnarchiveOperationException: unknown class NotRegistered"));
    assert(!g.wakes && !g.connections && g.reads == 1);
    puts(err.message);
    data = read_file("Info.plist", &n);
    assert(storyboard_load(data, n, NULL, resource, &rt, &err) == TC_OK);
    assert(g.wakes == 4 && g.reads == 2);
    puts("PASS storyboard initial, explicit, missing and unsafe scene");
}
