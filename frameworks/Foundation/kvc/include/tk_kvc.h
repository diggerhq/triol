/* N06 exported API: key-value coding, key-value observing, NSExpression /
 * NSPredicate and NSAttributedString. Tirol-original, Apache-2.0.
 *
 * Each function is the C body of the Foundation method named beside it; the
 * Objective-C method shims are added when the objc runtime lands. */
#ifndef TK_KVC_H
#define TK_KVC_H
#include "tk_rt.h"

/* ---- text helpers used across the core */
tk_size tk_strlen(const char *s);
char *tk_strdup(const char *s);
char *tk_strndup(const char *s, tk_size n);

/* ---- KVC (NSKeyValueCoding) */
id tk_valueForKey(id obj, const char *key);              /* -valueForKey: */
id tk_valueForKeyPath(id obj, const char *keyPath);      /* -valueForKeyPath: */
void tk_setValueForKey(id obj, id value, const char *key);          /* -setValue:forKey: */
void tk_setValueForKeyPath(id obj, id value, const char *keyPath);  /* -setValue:forKeyPath: */

/* ---- KVO (NSKeyValueObserving) */
enum {
    TK_KVO_NEW = 1, TK_KVO_OLD = 2, TK_KVO_INITIAL = 4, TK_KVO_PRIOR = 8, /* NSKeyValueObservingOptions */
};
enum { TK_KVO_SETTING = 1 }; /* NSKeyValueChangeSetting */
/* The change dictionary, as a struct. new/old are NSNull when the value was nil
 * and the option asked for it; nil when the option was not requested. */
typedef struct tk_change {
    int kind;
    id new_value, old_value;
    int is_prior;
} tk_change;
/* The observer receives -observeValueForKeyPath:ofObject:change:context:, encoded
 * "v@:**^v^v" here: void (*)(id self, SEL, const char *keyPath, id object,
 * const tk_change *change, void *context). */
typedef void (*tk_observe_imp)(id self, SEL cmd, const char *keyPath, id object,
                               const tk_change *change, void *context);
void tk_addObserver(id obj, id observer, const char *keyPath, int options, void *context);
/* 0 and NSRangeException when the observer is not registered for keyPath. */
int tk_removeObserver(id obj, id observer, const char *keyPath, void *context);
void tk_willChangeValueForKey(id obj, const char *key);
void tk_didChangeValueForKey(id obj, const char *key);
int tk_observation_count(id obj); /* registered (observer, keyPath) pairs, for tests */

/* ---- NSExpression / NSPredicate */
typedef struct tk_expr tk_expr;
typedef struct tk_pred tk_pred;
/* +predicateWithFormat:argumentArray:. NULL and NSInvalidArgumentException on a
 * parse error. args may be NULL when the format has no % specifiers. */
tk_pred *tk_predicate_parse(const char *format, const id *args, tk_size nargs);
tk_expr *tk_expression_parse(const char *format, const id *args, tk_size nargs);
char *tk_predicate_format(const tk_pred *p);   /* -predicateFormat, malloc'd */
char *tk_expression_format(const tk_expr *e);  /* -description, malloc'd */
/* -evaluateWithObject:substitutionVariables:. vars is a flat name/value list. */
int tk_predicate_evaluate(const tk_pred *p, id obj, const char *const *var_names,
                          const id *var_values, tk_size nvars);
id tk_expression_value(const tk_expr *e, id obj);  /* -expressionValueWithObject:context: */
id tk_array_filtered(id array, const tk_pred *p);  /* -filteredArrayUsingPredicate: */
void tk_predicate_free(tk_pred *p);
void tk_expression_free(tk_expr *e);

/* ---- NSAttributedString / NSMutableAttributedString. Lengths and ranges are in
 * UTF-16 code units, as in Foundation. Attribute values are ids compared with
 * -isEqual: when runs coalesce. */
typedef struct tk_range { tk_size location, length; } tk_range;
typedef struct tk_attrs tk_attrs;   /* an immutable attribute dictionary */
typedef struct tk_astr tk_astr;
tk_attrs *tk_attrs_make(tk_size n, const char *const *names, const id *values);
void tk_attrs_release(tk_attrs *a);
tk_size tk_attrs_count(const tk_attrs *a);
const char *tk_attrs_name(const tk_attrs *a, tk_size i);  /* sorted by name */
id tk_attrs_get(const tk_attrs *a, const char *name);
tk_astr *tk_astr_make(const char *utf8, const tk_attrs *attrs);  /* -initWithString:attributes: */
void tk_astr_free(tk_astr *s);
tk_size tk_astr_length(const tk_astr *s);
char *tk_astr_string(const tk_astr *s);   /* -string as UTF-8, malloc'd */
/* -attributesAtIndex:effectiveRange:. NULL and NSRangeException when out of bounds. */
const tk_attrs *tk_astr_attributes_at(const tk_astr *s, tk_size i, tk_range *effective);
id tk_astr_attribute_at(const tk_astr *s, const char *name, tk_size i, tk_range *effective);
/* -attribute:atIndex:longestEffectiveRange:inRange: */
id tk_astr_attribute_longest(const tk_astr *s, const char *name, tk_size i, tk_range *longest,
                             tk_range in);
int tk_astr_set_attributes(tk_astr *s, const tk_attrs *attrs, tk_range r);  /* 0 on NSRangeException */
int tk_astr_add_attribute(tk_astr *s, const char *name, id value, tk_range r);
int tk_astr_remove_attribute(tk_astr *s, const char *name, tk_range r);
/* -replaceCharactersInRange:withString:. New text takes the attributes of the first
 * replaced character, or of the character before when the range is empty. */
int tk_astr_replace(tk_astr *s, tk_range r, const char *utf8);
/* -enumerateAttribute:inRange:options:0 usingBlock: (a function instead of a block). */
typedef void (*tk_astr_visit)(void *ctx, id value, tk_range r, int *stop);
void tk_astr_enumerate_attribute(const tk_astr *s, const char *name, tk_range in,
                                 tk_astr_visit f, void *ctx);
tk_size tk_astr_run_count(const tk_astr *s);  /* internal run count, for coalescing tests */
#endif
