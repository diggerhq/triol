/* Host harness for the Darwin-carried FreeBSD collate code (original,
 * Apache-2.0). Links the fetched darling-libc collate.c, wcscoll.c,
 * strcoll.c and strxfrm.c (never committed) and answers the proto.h
 * protocol through them.
 *   darwin-harness LOCALEDIR NAME   __collate_load_tables(NAME) reading
 *                                   LOCALEDIR/NAME/LC_COLLATE; NAME "C" uses
 *                                   the built-in table. UTF-8 decoding when
 *                                   NAME contains "UTF-8", else bytes.
 * A load failure prints "REJECT <errno name>" and exits 1. */
#include "xlocale_private.h"
#include <fcntl.h>
#include "collate.h"
#include "../../src/proto.h"

struct _xlocale __global_locale;
tirol_locale_t __current_locale(void) { return &__global_locale; }
static const char *locale_dir;

int __open_path_locale(const char *sub)
{
	char p[4096];
	snprintf(p, sizeof p, "%s/%s", locale_dir, sub);
	return open(p, O_RDONLY);
}

void *reallocf(void *p, size_t n)
{
	void *q = realloc(p, n);
	if (!q)
		free(p);
	return q;
}

/* Only the regex/equivalence-class helpers in collate.c use these. */
int iswlower_l(wint_t c, tirol_locale_t l) { (void)c; (void)l; abort(); }
wint_t towlower_l(wint_t c, tirol_locale_t l) { (void)c; (void)l; abort(); }

/* Original decoder standing in for Darwin's mbsrtowcs_l: strict UTF-8 (no
 * overlongs, surrogates or values above U+10FFFF) or one byte per char. */
static long decode(wchar_t *dst, const char *s, size_t max)
{
	const unsigned char *p = (const unsigned char *)s;
	size_t o = 0;
	while (*p) {
		unsigned c = *p, min = 0;
		int more = 0, i;
		if (__global_locale.utf8 && c >= 0x80) {
			if (c >= 0xc2 && c <= 0xdf) { more = 1; c &= 0x1f; min = 0x80; }
			else if (c >= 0xe0 && c <= 0xef) { more = 2; c &= 0x0f; min = 0x800; }
			else if (c >= 0xf0 && c <= 0xf4) { more = 3; c &= 0x07; min = 0x10000; }
			else return -1;
			for (i = 1; i <= more; i++) {
				if ((p[i] & 0xc0) != 0x80)
					return -1;
				c = c << 6 | (p[i] & 0x3f);
			}
			if (c < min || c > 0x10ffff || (c >= 0xd800 && c <= 0xdfff))
				return -1;
		}
		if (dst && o < max)
			dst[o] = (wchar_t)c;
		o++;
		p += more + 1;
	}
	return (long)o;
}

size_t mbsrtowcs_l(wchar_t *dst, const char **src, size_t len, mbstate_t *ps, tirol_locale_t l)
{
	long n = decode(dst, *src, dst ? len : 0);
	(void)ps; (void)l;
	if (n < 0) {
		errno = EILSEQ;
		return (size_t)-1;
	}
	if (dst && (size_t)n < len)
		dst[n] = 0;
	return (size_t)n;
}

size_t mbstowcs_l(wchar_t *dst, const char *src, size_t len, tirol_locale_t l)
{
	return mbsrtowcs_l(dst, &src, len, NULL, l);
}

size_t mbrtowc_l(wchar_t *w, const char *s, size_t n, mbstate_t *ps, tirol_locale_t l)
{
	(void)w; (void)s; (void)n; (void)ps; (void)l;
	abort(); /* regex helpers only */
}

int strcoll_l(const char *, const char *, tirol_locale_t);
size_t strxfrm_l(char *, const char *, size_t, tirol_locale_t);

static int coll(const char *a, const char *b) { return strcoll_l(a, b, &__global_locale); }
static size_t xfrm(char *d, const char *s, size_t n) { return strxfrm_l(d, s, n, &__global_locale); }
static int wcoll(const char *a, const char *b, int *ok)
{
	wchar_t *wa = malloc((strlen(a) + 1) * sizeof(wchar_t));
	wchar_t *wb = malloc((strlen(b) + 1) * sizeof(wchar_t));
	int r = 0;
	*ok = wa && wb && mbstowcs_l(wa, a, strlen(a) + 1, NULL) != (size_t)-1 &&
	    mbstowcs_l(wb, b, strlen(b) + 1, NULL) != (size_t)-1;
	if (*ok)
		r = wcscoll_l(wa, wb, &__global_locale);
	free(wa);
	free(wb);
	return r;
}

static const char *errname(int e)
{
	switch (e) {
	case EFTYPE: return "EFTYPE";
	case EINVAL: return "EINVAL";
	case ENOENT: return "ENOENT";
	case ENOMEM: return "ENOMEM";
	default: return strerror(e);
	}
}

int main(int argc, char **argv)
{
	static const struct proto_ops ops = { coll, wcoll, xfrm };
	extern struct xlocale_collate __xlocale_C_collate;
	if (argc != 3) {
		fprintf(stderr, "usage: darwin-harness LOCALEDIR NAME\n");
		return 2;
	}
	locale_dir = argv[1];
	__global_locale.utf8 = strstr(argv[2], "UTF-8") != NULL;
	__global_locale.components[XLC_COLLATE] = &__xlocale_C_collate;
	errno = 0;
	if (__collate_load_tables(argv[2], &__global_locale) == _LDP_ERROR) {
		printf("REJECT %s\n", errname(errno));
		return 1;
	}
	printf("LOADED\n");
	fflush(stdout);
	return proto_run(&ops);
}
