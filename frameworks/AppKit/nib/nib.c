// SPDX-License-Identifier: Apache-2.0
#include "nib.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { MAX_OBJECTS = 16384, MAX_BYTES = 16 * 1024 * 1024, NAME = 256 };
typedef tc_value Value;
#define get tc_dict_get_cstr
#define equal tc_string_eq_cstr

static int fail(tc_error *err, int code, const char *message) {
    err->code = code;
    snprintf(err->message, sizeof err->message, "%s", message);
    return code;
}

static int is(const Value *v, tc_type type) {
    return v && tc_type_of(v) == type;
}

static int name(const Value *v, char out[NAME]) {
    if (!is(v, TC_STRING)) return 0;
    size_t n;
    const uint16_t *s = tc_string_chars(v, &n);
    if (!n || n >= NAME) return 0;
    for (size_t i = 0; i < n; i++) {
        if (s[i] < 32 || s[i] > 126) return 0;
        out[i] = (char)s[i];
    }
    out[n] = 0;
    return 1;
}

// UID zero is reserved for $null. Never index by an unchecked archive UID.
static size_t uid(const Value *pool, const Value *ref) {
    if (!is(ref, TC_UID)) return 0;
    uint64_t index = tc_uid_value(ref);
    return index < tc_count(pool) ? (size_t)index : 0;
}

static Value *resolve(const Value *pool, const Value *ref) {
    size_t index = uid(pool, ref);
    return index ? tc_array_get(pool, index) : NULL;
}

static Value *class_of(const Value *pool, const Value *obj) {
    return get(resolve(pool, get(obj, "$class")), "$classname");
}

static Value *list(const Value *pool, const Value *ref) {
    Value *array = resolve(pool, ref);
    Value *cls = class_of(pool, array);
    if (!equal(cls, "NSArray") && !equal(cls, "NSMutableArray")) return NULL;
    Value *items = get(array, "NS.objects");
    return is(items, TC_ARRAY) && tc_count(items) <= MAX_OBJECTS ? items : NULL;
}

typedef struct {
    size_t source, target;
    nib_kind kind;
    char label[NAME], path[NAME];
} Edge;

static int parse_edge(const Value *pool, Value *obj, Edge *e, tc_error *err) {
    Value *cls = class_of(pool, obj);
    if (equal(cls, "NSNibOutletConnector")) e->kind = NIB_OUTLET;
    else if (equal(cls, "NSNibControlConnector")) e->kind = NIB_ACTION;
    else if (equal(cls, "NSNibBindingConnector")) e->kind = NIB_BINDING_PLACEHOLDER;
    else if (cls) return tc_unsupported("nib_connector", err);
    else return fail(err, TC_ERR_CODER_READ_CORRUPT, "invalid connector");

    e->source = uid(pool, get(obj, "NSSource"));
    const Value *dest = get(obj, "NSDestination");
    e->target = uid(pool, dest);
    int responder = e->kind == NIB_ACTION && is(dest, TC_UID) && !tc_uid_value(dest);
    int binding = e->kind == NIB_BINDING_PLACEHOLDER;
    if (!e->source || (!e->target && !responder) ||
        !name(resolve(pool, get(obj, binding ? "NSBinding" : "NSLabel")), e->label) ||
        (binding && !name(resolve(pool, get(obj, "NSKeyPath")), e->path)))
        return fail(err, TC_ERR_CODER_READ_CORRUPT, "invalid connection");
    return TC_OK;
}

static int instantiate(Value *archive, const nib_runtime *rt, tc_error *err) {
    Value *pool = get(archive, "$objects");
    Value *version = get(archive, "$version");
    if (!equal(get(archive, "$archiver"), "NSKeyedArchiver") ||
        !is(pool, TC_ARRAY) || !tc_count(pool) || tc_count(pool) > MAX_OBJECTS ||
        !equal(tc_array_get(pool, 0), "$null") || !is(version, TC_INT))
        return fail(err, TC_ERR_CODER_READ_CORRUPT, "invalid keyed archive");
    if (tc_int_is128(version) || tc_int_value(version) != 100000)
        return tc_unsupported("nib_version", err);

    Value *data = resolve(pool, get(get(archive, "$top"), "IB.objectdata"));
    if (!equal(class_of(pool, data), "NSIBObjectData"))
        return fail(err, TC_ERR_CODER_READ_CORRUPT, "missing IB.objectdata");
    size_t owner = uid(pool, get(data, "NSRoot"));
    Value *keys = list(pool, get(data, "NSObjectsKeys"));
    Value *parents = list(pool, get(data, "NSObjectsValues"));
    Value *links = list(pool, get(data, "NSConnections"));
    if (!owner || !equal(class_of(pool, tc_array_get(pool, owner)), "NSCustomObject") ||
        !keys || !parents || tc_count(keys) != tc_count(parents) || !links)
        return fail(err, TC_ERR_CODER_READ_CORRUPT, "invalid object table");

    void **instances = calloc(tc_count(pool), sizeof *instances);
    Edge *edges = calloc(tc_count(links) + 1, sizeof *edges);
    if (!instances || !edges) {
        fail(err, TC_ERR_NOMEM, "nib allocation");
        goto done;
    }
    instances[owner] = rt->owner;
    // Allocate every identity first, including forward references.
    for (size_t i = 0; i < tc_count(keys); i++) {
        size_t id = uid(pool, tc_array_get(keys, i));
        if (id == owner) continue;
        if (!id || instances[id]) goto malformed;
        Value *obj = tc_array_get(pool, id);
        Value *cls = class_of(pool, obj);
        if (equal(cls, "NSCustomObject")) cls = resolve(pool, get(obj, "NSClassName"));
        else if (equal(cls, "NSWindowTemplate")) cls = resolve(pool, get(obj, "NSWindowClass"));
        char type[NAME];
        if (!name(cls, type)) goto malformed;
        instances[id] = rt->allocate(rt->context, type);
        if (!instances[id]) {
            err->code = TC_ERR_CODER_INVALID_VALUE;
            snprintf(err->message, sizeof err->message,
                     "NSInvalidUnarchiveOperationException: unknown class %.190s", type);
            goto done;
        }
    }
    for (size_t i = 0; i < tc_count(links); i++) {
        Edge *e = &edges[i];
        if (parse_edge(pool, resolve(pool, tc_array_get(links, i)), e, err)) goto done;
        if (!instances[e->source] || (e->target && !instances[e->target])) goto malformed;
    }
    for (size_t i = 0; i < tc_count(keys); i++) {
        size_t id = uid(pool, tc_array_get(keys, i));
        if (id == owner) continue;
        size_t parent = uid(pool, tc_array_get(parents, i));
        if (!instances[parent]) goto malformed;
        if (!rt->initialize(rt->context, instances[id], instances[parent],
                            tc_array_get(pool, id), pool, instances)) goto rejected;
    }
    for (size_t i = 0; i < tc_count(links); i++) {
        Edge *e = &edges[i];
        if (!rt->connect(rt->context, e->kind, instances[e->source], instances[e->target],
                         e->label, e->path[0] ? e->path : NULL)) goto rejected;
    }
    for (size_t i = 0; i < tc_count(keys); i++) {
        size_t id = uid(pool, tc_array_get(keys, i));
        if (id != owner) rt->awake(rt->context, instances[id]);
    }
    rt->awake(rt->context, rt->owner);
    goto done;
malformed:
    fail(err, TC_ERR_CODER_READ_CORRUPT, "invalid nib object reference");
    goto done;
rejected:
    fail(err, TC_ERR_CODER_INVALID_VALUE, "runtime rejected nib");
done:
    free(edges);
    free(instances);
    return err->code;
}

int nib_load(const uint8_t *bytes, size_t n, const nib_runtime *rt, tc_error *err) {
    *err = (tc_error){0};
    if (!bytes || !n || n > MAX_BYTES)
        return fail(err, TC_ERR_CODER_READ_CORRUPT, "invalid nib size");
    if (!rt || !rt->owner || !rt->allocate || !rt->initialize || !rt->connect || !rt->awake)
        return tc_unsupported("nib_runtime", err);
    if (n >= 10 && !memcmp(bytes, "NIBArchive", 10))
        return tc_unsupported("nib_archive", err);
    Value *root = tc_bplist_read(bytes, n, err);
    if (!root) return err->code;
    int result = instantiate(root, rt, err);
    tc_release(root);
    return result;
}

int storyboard_load(const uint8_t *info, size_t n, const char *identifier,
                    nib_resource lookup, const nib_runtime *rt, tc_error *err) {
    *err = (tc_error){0};
    if (!info || !n || n > MAX_BYTES)
        return fail(err, TC_ERR_CODER_READ_CORRUPT, "invalid Info.plist size");
    if (!lookup || !rt) return tc_unsupported("storyboard_runtime", err);
    Value *root = tc_plist_read(info, n, NULL, err);
    if (!root) return err->code;
    char entry[NAME], stem[NAME];
    if (!identifier && name(get(root, "NSStoryboardDesignatedEntryPointIdentifier"), entry))
        identifier = entry;
    Value *map = get(root, "NSStoryboardIdentifierToNibNameMap");
    int found = identifier && name(get(map, identifier), stem);
    tc_release(root);
    if (!found) return fail(err, TC_ERR_CODER_VALUE_NOT_FOUND, "unknown scene");
    if (strpbrk(stem, "/\\:") || !strcmp(stem, ".") || !strcmp(stem, ".."))
        return fail(err, TC_ERR_CODER_READ_CORRUPT, "invalid scene stem");
    size_t length = 0;
    const uint8_t *bytes = lookup(rt->context, stem, &length);
    if (!bytes) return fail(err, TC_ERR_CODER_VALUE_NOT_FOUND, "missing scene nib");
    return nib_load(bytes, length, rt, err);
}
