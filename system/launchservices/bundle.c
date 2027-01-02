#include "bundle.h"
#include <string.h>

static const Value *get(const Value *dict, const char *key) {
    if (!dict || dict->kind != DICT) return NULL;
    for (size_t i = 0; i < dict->count; ++i) {
        const Value *v = &dict->children[i];
        if (v->key && !strcmp(v->key, key)) return v;
    }
    return NULL;
}

static const char *string(const Value *v) {
    return v && v->kind == STRING ? v->text : NULL;
}

static const char *one(const Value *v) {
    if (v && v->kind == ARRAY && v->count == 1) return string(v->children);
    return string(v);
}

static Status documents(Registration *out, const Value *list) {
    if (!list) return OK;
    if (list->kind != ARRAY) return INVALID;
    if (list->count > LS_MAX) return FULL;
    Bundle *b = &out->bundle;
    for (size_t i = 0; i < list->count; ++i) {
        const Value *entry = &list->children[i];
        const char *role = string(get(entry, "CFBundleTypeRole"));
        const Value *rank = get(entry, "LSHandlerRank");
        if (rank && !string(rank)) return INVALID;
        const Value *types = get(entry, "LSItemContentTypes");
        const Value *tags = types ? types : get(entry, "CFBundleTypeExtensions");
        if (!tags || tags->kind != ARRAY || !tags->count) return INVALID;
        if (tags->count > LS_MAX - b->ndocs) return FULL;
        for (size_t j = 0; j < tags->count; ++j) {
            const char *tag = string(&tags->children[j]);
            out->docs[b->ndocs++] = (Document){role, string(rank),
                                               types ? tag : NULL, types ? NULL : tag};
        }
    }
    return OK;
}

static Status urls(Registration *out, const Value *list) {
    if (!list) return OK;
    if (list->kind != ARRAY) return INVALID;
    if (list->count > LS_MAX) return FULL;
    Bundle *b = &out->bundle;
    for (size_t i = 0; i < list->count; ++i) {
        const Value *schemes = get(&list->children[i], "CFBundleURLSchemes");
        if (!schemes || schemes->kind != ARRAY || !schemes->count) return INVALID;
        if (schemes->count > LS_MAX - b->nschemes) return FULL;
        for (size_t j = 0; j < schemes->count; ++j)
            out->schemes[b->nschemes++] = string(&schemes->children[j]);
    }
    return OK;
}

Status register_bundle(Registry *r, Registration *out, const char *path, const Value *info) {
    for (size_t i = 0; i < r->count; ++i)
        if (r->apps[i] == &out->bundle) return CONFLICT;
    out->bundle = (Bundle){
        .id = string(get(info, "CFBundleIdentifier")),
        .name = string(get(info, "CFBundleName")),
        .path = path, .executable = string(get(info, "CFBundleExecutable")),
        .docs = out->docs, .schemes = out->schemes, .exports = out->types
    };
    Status status = documents(out, get(info, "CFBundleDocumentTypes"));
    if (status != OK) return status;
    status = urls(out, get(info, "CFBundleURLTypes"));
    if (status != OK) return status;
    const Value *list = get(info, "UTExportedTypeDeclarations");
    if (list) {
        if (list->kind != ARRAY) return INVALID;
        if (list->count > LS_TYPES) return FULL;
        for (size_t i = 0; i < list->count; ++i) {
            const Value *entry = &list->children[i];
            const Value *parent = get(entry, "UTTypeConformsTo");
            const Value *ext = get(get(entry, "UTTypeTagSpecification"),
                                   "public.filename-extension");
            if ((parent && !one(parent)) || !one(ext)) return UNSUPPORTED;
            out->types[out->bundle.nexports++] = (Type){
                string(get(entry, "UTTypeIdentifier")), one(parent), one(ext)
            };
        }
    }
    return ls_register(r, &out->bundle);
}
