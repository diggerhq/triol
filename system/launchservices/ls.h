#ifndef TIROL_LS_H
#define TIROL_LS_H
#include <stddef.h>

/* Immutable projection of an N04 bundle. All strings and arrays must
 * outlive the registry. The caller serializes registration and queries. */
typedef struct {
    const char *role, *rank, *uti, *extension;
} Document; /* one row per LSItemContentTypes or legacy extension */
typedef struct {
    const char *id, *parent, *extension;
} Type;
typedef struct {
    const char *id, *name, *path, *executable;
    const Document *docs;
    size_t ndocs;
    const char *const *schemes;
    size_t nschemes;
    const Type *exports;
    size_t nexports;
} Bundle;

enum { LS_MAX = 64, LS_TYPES = 128 };
typedef struct {
    const Bundle *apps[LS_MAX];
    size_t count;
    const Type *types[LS_TYPES];
    size_t ntypes;
} Registry;
typedef enum { OK, INVALID, FULL, CONFLICT, NO_HANDLER, FAILED, UNSUPPORTED } Status;
typedef struct {
    const char *original;
    const char *file; /* decoded path for local files, NULL for other URLs */
} Target;
typedef struct {
    Registry registry;
    Status (*resolve)(const char *, Target *);
    Status (*launch)(const Bundle *, const Target *); /* NULL target: activate */
    void (*unsupported)(const char *reason); /* trusted runtime trap */
} Workspace;

void ls_init(Registry *);
Status ls_register(Registry *, const Bundle *);
const char *ut_for_extension(const Registry *, const char *);
int ut_conforms(const Registry *, const char *, const char *);
const Bundle *workspace_application(const Registry *, const char *name);
const Bundle *workspace_handler(const Registry *, const Target *);
Status ls_open(Workspace *, const char *app, const char *item);
Status workspace_open_url(Workspace *, const char *url);
Status open_cli(Workspace *, int argc, char **argv);
#endif
