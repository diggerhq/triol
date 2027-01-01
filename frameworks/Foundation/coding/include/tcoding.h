/*
 * tcoding: Tirol Foundation archiving and serialization core (ticket N05).
 *
 * Original C11 code. Format facts come from public documentation and from
 * reading swift-corelibs-foundation (Apache-2.0) as data; see PROVENANCE.json.
 *
 * Layers:
 *   tc_value      property-list value tree (what CFPropertyList holds)
 *   bplist/xml    NSPropertyListSerialization formats (binary v1.0, XML v1.0)
 *   json          NSJSONSerialization
 *   keyed coder   NSKeyedArchiver / NSKeyedUnarchiver / keyed NSCoder, with
 *                 secure coding, over a caller-supplied object runtime
 *                 (tc_runtime). The Foundation classes (N02) plug in there;
 *                 tests/ carries a stub object graph until N02 lands.
 *
 * Ownership: every function returning tc_value* returns a +1 reference; the
 * caller releases it with tc_release. Containers retain their children.
 * Nothing here is thread-safe: one value tree or coder per thread at a time.
 */
#ifndef TCODING_H
#define TCODING_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ---- errors (Cocoa error codes, NSCocoaErrorDomain) ---- */
enum {
    TC_OK = 0,
    TC_ERR_PLIST_READ_CORRUPT = 3840,      /* NSPropertyListReadCorruptError */
    TC_ERR_PLIST_READ_UNKNOWN_VERSION = 3841,
    TC_ERR_PLIST_WRITE_INVALID = 3851,     /* NSPropertyListWriteInvalidError */
    TC_ERR_CODER_READ_CORRUPT = 4864,      /* NSCoderReadCorruptError */
    TC_ERR_CODER_VALUE_NOT_FOUND = 4865,   /* NSCoderValueNotFoundError */
    TC_ERR_CODER_INVALID_VALUE = 4866,     /* NSCoderInvalidValueError */
    TC_ERR_NOMEM = -1,
    TC_ERR_UNSUPPORTED = -2                /* traps as T0 UNSUPPORTED in the guest */
};

typedef struct tc_error {
    int code;
    char message[256]; /* NSDebugDescriptionErrorKey text */
} tc_error;

/* Unimplemented entry points call this. `what` matches [0-9a-z_]{1,32} (the
 * serial contract's UNSUPPORTED token). The default hook writes one line to
 * stderr; the guest build installs a hook that raises the T0 UNSUPPORTED trap. */
typedef void (*tc_unsupported_hook)(const char *what);
void tc_set_unsupported_hook(tc_unsupported_hook hook);
int tc_unsupported(const char *what, tc_error *err);

/* ---- property-list values ---- */
typedef enum tc_type {
    TC_BOOL, TC_INT, TC_REAL, TC_DATE, TC_DATA, TC_STRING,
    TC_ARRAY, TC_DICT, TC_UID,
    TC_NULL /* JSON null (NSNull); not a property-list type */
} tc_type;

typedef struct tc_value tc_value;

tc_value *tc_retain(tc_value *v);
void tc_release(tc_value *v);
tc_type tc_type_of(const tc_value *v);

tc_value *tc_bool(int b);
tc_value *tc_int(int64_t i);
tc_value *tc_uint(uint64_t u);            /* > INT64_MAX becomes a 128-bit CFNumber */
tc_value *tc_int128(int64_t hi, uint64_t lo);
tc_value *tc_real(double d);              /* NSNumber numberWithDouble: */
tc_value *tc_real32(float f);             /* NSNumber numberWithFloat: */
tc_value *tc_date(double abs_time);       /* seconds since 2001-01-01T00:00:00Z */
tc_value *tc_data(const void *bytes, size_t n);
tc_value *tc_string_utf8(const char *s, size_t n);   /* invalid UTF-8 -> NULL */
tc_value *tc_string_cstr(const char *s);
tc_value *tc_string_utf16(const uint16_t *u, size_t n);
tc_value *tc_array(void);
tc_value *tc_dict(void);
tc_value *tc_uid(uint64_t v);
tc_value *tc_null(void);

/* Containers take their own reference (the caller keeps theirs). */
int tc_array_append(tc_value *arr, tc_value *item);
/* Sets key (string) to val; replaces an existing equal key in place. */
int tc_dict_set(tc_value *dict, tc_value *key, tc_value *val);
int tc_dict_set_cstr(tc_value *dict, const char *key, tc_value *val);

int tc_bool_value(const tc_value *v);
int tc_int_is128(const tc_value *v);
int64_t tc_int_value(const tc_value *v);          /* low 64 bits as signed */
void tc_int128_value(const tc_value *v, int64_t *hi, uint64_t *lo);
double tc_real_value(const tc_value *v);         /* TC_REAL or TC_INT */
int tc_real_is32(const tc_value *v);
double tc_date_value(const tc_value *v);
const uint8_t *tc_data_bytes(const tc_value *v, size_t *n);
const uint16_t *tc_string_chars(const tc_value *v, size_t *n);
/* Returns a malloc'd NUL-terminated UTF-8 copy (lone surrogates -> U+FFFD). */
char *tc_string_dup_utf8(const tc_value *v);
int tc_string_eq_cstr(const tc_value *v, const char *ascii);
size_t tc_count(const tc_value *v);                 /* array/dict count */
tc_value *tc_array_get(const tc_value *v, size_t i);  /* borrowed */
tc_value *tc_dict_key_at(const tc_value *v, size_t i);/* borrowed, in order */
tc_value *tc_dict_val_at(const tc_value *v, size_t i);/* borrowed */
tc_value *tc_dict_get(const tc_value *v, const tc_value *key); /* borrowed */
tc_value *tc_dict_get_cstr(const tc_value *v, const char *key); /* borrowed */
uint64_t tc_uid_value(const tc_value *v);

/* Deep structural equality (NSObject isEqual: on plist types). Int and real
 * compare numerically, as NSNumber does; bool never equals a number. */
int tc_equal(const tc_value *a, const tc_value *b);

/* ---- NSPropertyListSerialization ---- */
typedef enum tc_plist_format {
    TC_FORMAT_OPENSTEP = 1,   /* read only in Apple's API; unsupported here */
    TC_FORMAT_XML = 100,
    TC_FORMAT_BINARY = 200
} tc_plist_format;

/* How the binary writer merges equal strings, numbers, dates and data.
 * Booleans, arrays, dicts and UIDs are never merged (CF's rule). */
typedef enum tc_unique_policy {
    TC_UNIQUE_CFEQUAL = 0,   /* default: CFEqual semantics (1 and 1.0 merge) */
    TC_UNIQUE_TYPED = 1,     /* equal value and same kind (int/real/...) */
    TC_UNIQUE_IDENTITY = 2   /* pointer identity only */
} tc_unique_policy;

typedef struct tc_buf {
    uint8_t *p;
    size_t n, cap;
} tc_buf;
void tc_buf_free(tc_buf *b);

int tc_plist_write(const tc_value *root, tc_plist_format fmt, tc_buf *out, tc_error *err);
int tc_bplist_write(const tc_value *root, tc_unique_policy pol, tc_buf *out, tc_error *err);
int tc_xmlplist_write(const tc_value *root, tc_buf *out, tc_error *err);
/* Detects the format; *fmt_out (optional) receives it. */
tc_value *tc_plist_read(const uint8_t *p, size_t n, tc_plist_format *fmt_out, tc_error *err);
tc_value *tc_bplist_read(const uint8_t *p, size_t n, tc_error *err);
tc_value *tc_xmlplist_read(const uint8_t *p, size_t n, tc_error *err);
/* isPropertyList:format: (UIDs are accepted only for binary and XML as CF does) */
int tc_plist_is_valid(const tc_value *v, tc_plist_format fmt);

/* ---- NSJSONSerialization ---- */
enum {
    TC_JSON_READ_MUTABLE_CONTAINERS = 1 << 0,
    TC_JSON_READ_MUTABLE_LEAVES = 1 << 1,
    TC_JSON_READ_FRAGMENTS = 1 << 2,
    TC_JSON_READ_JSON5 = 1 << 3,          /* unsupported: traps */
    TC_JSON_READ_TOP_DICT = 1 << 4        /* topLevelDictionaryAssumed: traps */
};
enum {
    TC_JSON_WRITE_PRETTY = 1 << 0,
    TC_JSON_WRITE_SORTED_KEYS = 1 << 1,
    TC_JSON_WRITE_FRAGMENTS = 1 << 2,
    TC_JSON_WRITE_NO_ESCAPE_SLASHES = 1 << 3
};
int tc_json_is_valid(const tc_value *v);
int tc_json_write(const tc_value *v, unsigned opts, tc_buf *out, tc_error *err);
tc_value *tc_json_read(const uint8_t *p, size_t n, unsigned opts, tc_error *err);

/* ---- keyed coding over an object runtime ---- */
typedef struct tc_class tc_class;
typedef struct tc_coder tc_coder;

/* The object runtime the coder talks to (Foundation/objc in the guest, a
 * stub in tests/). Objects are opaque pointers. */
typedef struct tc_runtime {
    void *ctx;
    const tc_class *(*class_of)(void *ctx, void *obj);
    const tc_class *(*class_named)(void *ctx, const char *name);
    /* NSString/NSNumber/NSData are archived as plain plist values. */
    const tc_class *(*class_for_plist)(void *ctx, const tc_value *v);
    void *(*retain)(void *ctx, void *obj);
    void (*release)(void *ctx, void *obj);
} tc_runtime;

struct tc_class {
    const char *name;
    const tc_class *super;
    int supports_secure_coding;          /* +supportsSecureCoding */
    const char *archive_name;            /* classForKeyedArchiver name, or NULL */
    /* Direct classes (NSString, NSNumber, NSData) archive as a plist value. */
    tc_value *(*to_plist)(void *ctx, void *obj);           /* +1 */
    void *(*from_plist)(void *ctx, const tc_value *v);     /* +1 object */
    /* Keyed classes: -encodeWithCoder:, +alloc, -initWithCoder:. init may
     * return another object (it then owns/consumes self as ObjC does) or NULL
     * on failure (self consumed). */
    int (*encode)(void *ctx, void *obj, tc_coder *c);
    void *(*alloc)(void *ctx, const tc_class *cls);
    void *(*init_with_coder)(void *ctx, void *self, tc_coder *c);
};

int tc_class_is_subclass(const tc_class *cls, const tc_class *of);

/* NSKeyedArchiver archivedDataWithRootObject:requiringSecureCoding:error: */
int tc_archive_root(const tc_runtime *rt, void *root, int requires_secure,
                    tc_plist_format fmt, tc_buf *out, tc_error *err);
/* Full archiver: create, encode keys at the top level, finish. */
tc_coder *tc_archiver_new(const tc_runtime *rt, int requires_secure);
int tc_archiver_finish(tc_coder *c, tc_plist_format fmt, tc_buf *out, tc_error *err);
tc_value *tc_archiver_plist(tc_coder *c);     /* +1; after finish */

/* NSKeyedUnarchiver unarchivedObjectOfClasses:fromData:error: (+1 object or
 * NULL with err set). `allowed` has n_allowed classes. */
void *tc_unarchive_root(const tc_runtime *rt, const uint8_t *p, size_t n,
                        int requires_secure, const tc_class *const *allowed,
                        size_t n_allowed, tc_error *err);
tc_coder *tc_unarchiver_new(const tc_runtime *rt, const uint8_t *p, size_t n,
                            int requires_secure, tc_error *err);
void tc_coder_free(tc_coder *c);
/* Sticky first error of a coder (decodingFailurePolicy = setErrorAndReturn). */
const tc_error *tc_coder_error(const tc_coder *c);
void tc_coder_fail(tc_coder *c, int code, const char *fmt, ...);
int tc_coder_requires_secure(const tc_coder *c);
void *tc_coder_ctx(const tc_coder *c);

/* NSCoder keyed encode API (archiver only). Return 0 or an error code. */
int tc_encode_object(tc_coder *c, const char *key, void *obj);
int tc_encode_conditional_object(tc_coder *c, const char *key, void *obj);
int tc_encode_bool(tc_coder *c, const char *key, int b);
int tc_encode_int(tc_coder *c, const char *key, int64_t v);  /* int, int32, int64, NSInteger */
int tc_encode_float(tc_coder *c, const char *key, float v);
int tc_encode_double(tc_coder *c, const char *key, double v);
int tc_encode_bytes(tc_coder *c, const char *key, const void *p, size_t n);
/* Foundation-internal array-of-references form used by NSArray ("NS.objects"). */
int tc_encode_object_array(tc_coder *c, const char *key, void *const *objs, size_t n);
/* Unkeyed (generic-key $0, $1, ...) encode; keyed archivers allow it. */
int tc_encode_object_unkeyed(tc_coder *c, void *obj);
/* Non-keyed NSCoder primitives (encodeValueOfObjCType:at:) trap. */
int tc_encode_value_of_objc_type(tc_coder *c, const char *type, const void *addr);

/* NSCoder keyed decode API (unarchiver only). */
int tc_contains_value(tc_coder *c, const char *key);
void *tc_decode_object(tc_coder *c, const char *key);  /* +1; secure: inherits allow-list */
void *tc_decode_object_of_classes(tc_coder *c, const char *key,
                                  const tc_class *const *allowed, size_t n); /* +1 */
int tc_decode_bool(tc_coder *c, const char *key);
int64_t tc_decode_int(tc_coder *c, const char *key);
float tc_decode_float(tc_coder *c, const char *key);
double tc_decode_double(tc_coder *c, const char *key);
/* Borrowed pointer valid until the coder is freed. */
const uint8_t *tc_decode_bytes(tc_coder *c, const char *key, size_t *n);
/* Decodes an array-of-references; returns count, fills *out (malloc'd,
 * +1 objects). Each element is checked against `allowed` when secure. */
size_t tc_decode_object_array(tc_coder *c, const char *key,
                              const tc_class *const *allowed, size_t n_allowed,
                              void ***out);
void *tc_decode_object_unkeyed(tc_coder *c);
/* Decodes a top-level key of an unarchiver. */
void *tc_unarchiver_decode_top(tc_coder *c, const char *key,
                               const tc_class *const *allowed, size_t n);

#ifdef __cplusplus
}
#endif
#endif
