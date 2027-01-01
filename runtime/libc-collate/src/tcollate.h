/* Tirol LC_COLLATE loader and strcoll/strxfrm/wcscoll engine (original,
 * Apache-2.0). Reads Darwin's "DARWIN 1.0" LC_COLLATE layout from bytes
 * (never by casting the file to a struct) and reproduces Darwin's observable
 * comparison and transform results. See ../README.md for the format facts. */
#ifndef TIROL_TCOLLATE_H
#define TIROL_TCOLLATE_H
#include <stddef.h>
#include <stdint.h>

#define TC_WEIGHTS_MAX 10   /* COLL_WEIGHTS_MAX on Darwin */
#define TC_STR_LEN 24       /* COLLATE_STR_LEN */
#define TC_SUBST_BIT 0x40000000
#define TC_MAX_PRI 0x7fffffff
#define TC_DIR_FORWARD 0x01
#define TC_DIR_BACKWARD 0x02
#define TC_DIR_POSITION 0x04
#define TC_DIR_UNDEFINED 0x08

enum tc_err {
	TC_OK = 0,
	TC_ERR_OPEN,
	TC_ERR_SHORT,               /* smaller than magic + version + info */
	TC_ERR_LEGACY_FORMAT,       /* "1.1A\n" legacy file: not supported here */
	TC_ERR_BAD_MAGIC,
	TC_ERR_BAD_DIRECTIVE_COUNT, /* 0 or more than TC_WEIGHTS_MAX */
	TC_ERR_UNSUPPORTED_DIRECTIVE, /* position, both directions, or unknown bits */
	TC_ERR_BAD_COUNT,           /* negative or absurd table count */
	TC_ERR_SUBST_DUP,           /* legacy flag, Darwin rejects it too */
	TC_ERR_SIZE_MISMATCH,       /* file size differs from the counts (truncated or padded) */
	TC_ERR_BAD_SUBST,           /* subst entry not self-indexed, unterminated, or bad weight */
	TC_ERR_BAD_CHAIN,           /* empty chain string */
	TC_ERR_UNSORTED_CHAIN,
	TC_ERR_UNSORTED_LARGE,
	TC_ERR_BAD_WEIGHT,          /* negative, above pri_count, or dangling subst reference */
	TC_ERR_NOMEM,
	TC_ERR_COUNT_
};
const char *tc_err_name(int err);

enum tc_codeset { TC_CODESET_BYTES, TC_CODESET_UTF8 };

struct tc_subst { int32_t val; int32_t str[TC_STR_LEN]; };
struct tc_chain { int32_t str[TC_STR_LEN]; int32_t pri[TC_WEIGHTS_MAX]; int len; };
struct tc_large { int32_t val; int32_t pri[TC_WEIGHTS_MAX]; };

struct tc_table {
	int builtin_c;              /* C/POSIX: no file, byte order */
	enum tc_codeset codeset;
	int ndir;
	uint8_t dir[TC_WEIGHTS_MAX];
	int chain_max_len;
	int32_t pri_count[TC_WEIGHTS_MAX];
	int32_t undef_pri[TC_WEIGHTS_MAX];
	int32_t flags;
	int32_t charpri[256][TC_WEIGHTS_MAX];
	int nsubst[TC_WEIGHTS_MAX];
	struct tc_subst *subst[TC_WEIGHTS_MAX];
	int nchain;
	struct tc_chain *chain;
	int nlarge;
	struct tc_large *large;
};

/* Parse a whole LC_COLLATE image. On failure returns a tc_err and leaves *t
 * empty (safe to tc_free). */
int tc_parse(struct tc_table *t, const unsigned char *buf, size_t len, enum tc_codeset cs);
int tc_load_file(struct tc_table *t, const char *path, enum tc_codeset cs);
void tc_builtin_c(struct tc_table *t);
void tc_free(struct tc_table *t);

/* Darwin semantics: results are sign-significant only. On an internal error
 * errno is set (EINVAL for a negative weight, ENOMEM) as Darwin does. */
int tc_wcscoll(const struct tc_table *t, const int32_t *a, const int32_t *b);
int tc_strcoll(const struct tc_table *t, const char *a, const char *b);
size_t tc_strxfrm(const struct tc_table *t, char *dst, const char *src, size_t len);

/* Multibyte decoding used by strcoll/strxfrm: returns a malloc'd
 * zero-terminated array, or NULL on an invalid sequence (errno EILSEQ). */
int32_t *tc_mbs_decode(enum tc_codeset cs, const char *s);
#endif
