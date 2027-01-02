// SPDX-License-Identifier: Apache-2.0
#pragma once
#include "tcoding.h"

typedef enum { NIB_OUTLET, NIB_ACTION, NIB_BINDING_PLACEHOLDER } nib_kind;
typedef struct {
    void *context;
    void *owner;
    // The caller owns an arena for this load and discards it on failure.
    // All strings and tc_values are borrowed for the duration of the call.
    void *(*allocate)(void *, const char *class_name);
    int (*initialize)(void *, void *object, void *parent, const tc_value *record,
                      const tc_value *objects, void *const *instances);
    int (*connect)(void *, nib_kind, void *source, void *target,
                   const char *label, const char *key_path);
    void (*awake)(void *, void *object);
} nib_runtime;

int nib_load(const uint8_t *, size_t, const nib_runtime *, tc_error *);
// Pass NULL identifier for the designated entry. The bundle supplies the
// borrowed bytes for a single validated resource stem, without ".nib".
typedef const uint8_t *(*nib_resource)(void *, const char *, size_t *);
int storyboard_load(const uint8_t *info, size_t, const char *identifier,
                    nib_resource, const nib_runtime *, tc_error *);
