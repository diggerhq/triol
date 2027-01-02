#ifndef TIROL_BUNDLE_H
#define TIROL_BUNDLE_H
#include "ls.h"

/* Read-only plist view. Dictionary children carry a key. */
typedef struct Value {
    const char *key;
    enum { STRING, ARRAY, DICT } kind;
    const char *text;
    const struct Value *children;
    size_t count;
} Value;

typedef struct {
    Bundle bundle;
    Document docs[LS_MAX];
    const char *schemes[LS_MAX];
    Type types[LS_TYPES];
} Registration;

/* Supply fresh storage for each successful registration. It and the
 * underlying plist strings remain borrowed until registry teardown. */
Status register_bundle(Registry *, Registration *, const char *path, const Value *info);
#endif
