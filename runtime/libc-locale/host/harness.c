/* L05-5 host harness (original, Apache-2.0).
 *
 *   harness LC_CTYPE DUMP      load with the fetched Darwin-carried FreeBSD
 *                              loader (_Read_RuneMagi), validate, then write the
 *                              0..0x10FFFF answer table (runetype, towlower,
 *                              towupper, wcwidth; 4 LE 32-bit words each)
 *   harness --walk LC_CTYPE    load, then walk the loaded ext ranges (harness
 *                              check, not the loader's) for order and overlap
 *
 * A load failure prints "REJECT <errno name>" and exits 1. Lookups use the
 * fetched ___runetype_l/___tolower_l/___toupper_l; the cache-or-search choice
 * and wcwidth follow Darwin's public __maskrune_l/__wcwidth_l semantics. */
#include "xlocale_private.h"
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

struct xlocale_ctype *_Read_RuneMagi(FILE *);
unsigned long ___runetype_l(__ct_rune_t, tirol_locale_t);
__ct_rune_t ___tolower_l(__ct_rune_t, tirol_locale_t);
__ct_rune_t ___toupper_l(__ct_rune_t, tirol_locale_t);

_RuneLocale _DefaultRuneLocale;
static struct _xlocale current;
tirol_locale_t __current_locale(void) { return &current; }

#define CT_R 0x00040000u
#define CT_SWM 0xe0000000u
#define CT_SWS 30

static unsigned maskrune(int c, unsigned long f)
{
	_RuneLocale *rl = current.ctype->_CurrentRuneLocale;
	unsigned long t = (c < 0 || c >= _CACHED_RUNES) ? ___runetype_l(c, &current) : rl->__runetype[c];
	return (unsigned)(t & f);
}

static int wcwidth_darwin(int c)
{
	unsigned x;
	if (c == 0)
		return 0;
	x = maskrune(c, CT_SWM | CT_R);
	if (x & CT_SWM)
		return (int)((x & CT_SWM) >> CT_SWS);
	return (x & CT_R) ? 1 : -1;
}

static const char *errname(int e)
{
	switch (e) {
	case EFTYPE: return "EFTYPE";
	case EINVAL: return "EINVAL";
	case ENOMEM: return "ENOMEM";
	default: return strerror(e);
	}
}

static int load(const char *path)
{
	FILE *fp = fopen(path, "rb");
	if (!fp) {
		perror(path);
		return 2;
	}
	errno = 0;
	current.ctype = _Read_RuneMagi(fp);
	fclose(fp);
	if (!current.ctype) {
		printf("REJECT %s %s\n", path, errname(errno));
		return 1;
	}
	return 0;
}

static void put32(FILE *f, uint32_t v)
{
	unsigned char b[4] = {v, v >> 8, v >> 16, v >> 24};
	fwrite(b, 1, 4, f);
}

static int walk(const char *what, const _RuneRange *r)
{
	for (int i = 0; i < r->__nranges; i++) {
		const _RuneEntry *e = &r->__ranges[i];
		if (e->__min > e->__max) {
			printf("HARNESS_BAD_RANGE %s %#x..%#x\n", what, e->__min, e->__max);
			return 1;
		}
		if (i && e->__min <= r->__ranges[i - 1].__max) {
			printf("HARNESS_OVERLAPPING_RANGES %s %#x..%#x after %#x..%#x\n", what, e->__min,
			       e->__max, r->__ranges[i - 1].__min, r->__ranges[i - 1].__max);
			return 1;
		}
	}
	return 0;
}

int main(int argc, char **argv)
{
	int rc;
	if (argc != 3) {
		fprintf(stderr, "usage: harness LC_CTYPE DUMP | harness --walk LC_CTYPE\n");
		return 2;
	}
	int walk_only = strcmp(argv[1], "--walk") == 0;
	const char *path = walk_only ? argv[2] : argv[1];
	if ((rc = load(path)) != 0)
		return rc;
	/* The upstream loader trusts range order. Validate before any lookup
	 * or output, including in the normal dump path. */
	_RuneLocale *rl = current.ctype->_CurrentRuneLocale;
	if (walk("runetype", &rl->__runetype_ext) || walk("maplower", &rl->__maplower_ext) ||
	    walk("mapupper", &rl->__mapupper_ext))
		return 1;
	if (walk_only) {
		printf("LOADED %s magic=%.8s encoding=%s\n", path, rl->__magic, rl->__encoding);
		return 0;
	}
	FILE *out = fopen(argv[2], "wb");
	if (!out) {
		perror(argv[2]);
		return 2;
	}
	for (int c = 0; c <= 0x10FFFF; c++) {
		put32(out, maskrune(c, 0xffffffffu));
		put32(out, (uint32_t)___tolower_l(c, &current));
		put32(out, (uint32_t)___toupper_l(c, &current));
		put32(out, (uint32_t)wcwidth_darwin(c));
	}
	fclose(out);
	printf("LOADED %s magic=%.8s encoding=%s\n", argv[1],
	       current.ctype->_CurrentRuneLocale->__magic, current.ctype->_CurrentRuneLocale->__encoding);
	return 0;
}
