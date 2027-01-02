/* Tirol LC_COLLATE loader and engine (original, Apache-2.0).
 *
 * Layout (little-endian, the arm64 target's native order; every field is read
 * with rd32, never by casting the buffer):
 *   0   char fmt[12]      "DARWIN 1.0\n" NUL-padded
 *   12  char version[12]  definition version, not checked by Darwin
 *   24  info (144 bytes)  u8 directive_count, u8 directive[10],
 *                         u8 chain_max_len, i32 pri_count[10], i32 flags,
 *                         i32 chain_count, i32 large_count,
 *                         i32 subst_count[10], i32 undef_pri[10]
 *   168 char table        256 x i32 pri[10]
 *       subst tables      for each level < directive_count:
 *                         subst_count[level] x (i32 val, i32 str[24])
 *       chain table       chain_count x (i32 str[24], i32 pri[10])
 *       large table       large_count x (i32 val, i32 pri[10])
 * The file size must equal the sum exactly (Darwin fails EINVAL otherwise).
 *
 * The lookup, wcscoll and strxfrm rules below reproduce what Darwin's libc
 * answers for such a file, including its quirks (see README.md): Darwin does
 * no extra "undefined" pass, a chain is found by a plain binary search (not
 * always the longest match), and strxfrm writes each weight as fixed-width
 * 6-bit digits from '0' with '.' between levels. */
#include "tcollate.h"
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define HDR_FMT 12
#define HDR_VER 12
#define INFO_SIZE 144
#define CHAR_SIZE (4 * TC_WEIGHTS_MAX)
#define SUBST_SIZE (4 + 4 * TC_STR_LEN)
#define CHAIN_SIZE (4 * TC_STR_LEN + 4 * TC_WEIGHTS_MAX)
#define LARGE_SIZE (4 + 4 * TC_WEIGHTS_MAX)
#define MAX_ENTRIES (1 << 22) /* far above any real table; bounds the size arithmetic */

static const char *const err_names[TC_ERR_COUNT_] = {
	"OK", "OPEN", "SHORT", "LEGACY_FORMAT", "BAD_MAGIC",
	"BAD_DIRECTIVE_COUNT", "UNSUPPORTED_DIRECTIVE", "BAD_COUNT",
	"SUBST_DUP", "SIZE_MISMATCH", "BAD_SUBST", "BAD_CHAIN",
	"UNSORTED_CHAIN", "UNSORTED_LARGE", "BAD_WEIGHT", "NOMEM",
};

const char *tc_err_name(int err)
{
	return (err >= 0 && err < TC_ERR_COUNT_) ? err_names[err] : "UNKNOWN";
}

static int32_t rd32(const unsigned char *p)
{
	return (int32_t)((uint32_t)p[0] | (uint32_t)p[1] << 8 |
	    (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24);
}

void tc_free(struct tc_table *t)
{
	int i;
	for (i = 0; i < TC_WEIGHTS_MAX; i++)
		free(t->subst[i]);
	free(t->chain);
	free(t->large);
	memset(t, 0, sizeof(*t));
}

void tc_builtin_c(struct tc_table *t)
{
	memset(t, 0, sizeof(*t));
	t->builtin_c = 1;
	t->codeset = TC_CODESET_BYTES;
}

static int str_cmp(const int32_t *a, const int32_t *b)
{
	int i;
	for (i = 0; i < TC_STR_LEN; i++) {
		if (a[i] != b[i])
			return a[i] < b[i] ? -1 : 1;
		if (a[i] == 0)
			return 0;
	}
	return 0;
}

/* A weight as stored in a char, chain or large entry at `level`. */
static int check_weight(const struct tc_table *t, int level, int32_t w)
{
	if (w < 0)
		return TC_ERR_BAD_WEIGHT;
	if (w & TC_SUBST_BIT)
		return (w & ~TC_SUBST_BIT) < t->nsubst[level] ? TC_OK : TC_ERR_BAD_WEIGHT;
	return w <= t->pri_count[level] ? TC_OK : TC_ERR_BAD_WEIGHT;
}

static int parse(struct tc_table *t, const unsigned char *buf, size_t len)
{
	const unsigned char *p, *info;
	size_t need;
	int i, j, z, e;

	if (len < HDR_FMT + HDR_VER + INFO_SIZE)
		return TC_ERR_SHORT;
	if (memcmp(buf, "1.1A\n", 5) == 0)
		return TC_ERR_LEGACY_FORMAT;
	if (memcmp(buf, "DARWIN 1.0\n\0", HDR_FMT) != 0)
		return TC_ERR_BAD_MAGIC;
	info = buf + HDR_FMT + HDR_VER;
	t->ndir = info[0];
	if (t->ndir < 1 || t->ndir > TC_WEIGHTS_MAX)
		return TC_ERR_BAD_DIRECTIVE_COUNT;
	for (z = 0; z < t->ndir; z++) {
		uint8_t d = info[1 + z];
		t->dir[z] = d;
		if ((d & ~(TC_DIR_FORWARD | TC_DIR_BACKWARD | TC_DIR_UNDEFINED)) ||
		    (d & TC_DIR_FORWARD && d & TC_DIR_BACKWARD))
			return TC_ERR_UNSUPPORTED_DIRECTIVE;
	}
	t->chain_max_len = info[11];
	for (z = 0; z < TC_WEIGHTS_MAX; z++) {
		t->pri_count[z] = rd32(info + 12 + 4 * z);
		t->nsubst[z] = z < t->ndir ? rd32(info + 64 + 4 * z) : 0;
		t->undef_pri[z] = rd32(info + 104 + 4 * z);
	}
	t->flags = rd32(info + 52);
	t->nchain = rd32(info + 56);
	t->nlarge = rd32(info + 60);
	if (t->flags & 1)
		return TC_ERR_SUBST_DUP;
	if (t->nchain < 0 || t->nchain > MAX_ENTRIES || t->nlarge < 0 || t->nlarge > MAX_ENTRIES)
		return TC_ERR_BAD_COUNT;
	for (z = 0; z < t->ndir; z++)
		if (t->nsubst[z] < 0 || t->nsubst[z] > MAX_ENTRIES || t->pri_count[z] < 0)
			return TC_ERR_BAD_COUNT;
	/* Bounded by MAX_ENTRIES, so this cannot overflow a 64-bit size_t. */
	need = HDR_FMT + HDR_VER + INFO_SIZE + 256 * (size_t)CHAR_SIZE +
	    (size_t)t->nchain * CHAIN_SIZE + (size_t)t->nlarge * LARGE_SIZE;
	for (z = 0; z < t->ndir; z++)
		need += (size_t)t->nsubst[z] * SUBST_SIZE;
	if (need != len)
		return TC_ERR_SIZE_MISMATCH;

	p = info + INFO_SIZE;
	for (i = 0; i < 256; i++, p += CHAR_SIZE)
		for (z = 0; z < TC_WEIGHTS_MAX; z++)
			t->charpri[i][z] = rd32(p + 4 * z);
	for (z = 0; z < t->ndir; z++) {
		if (!t->nsubst[z])
			continue;
		if (!(t->subst[z] = calloc((size_t)t->nsubst[z], sizeof(struct tc_subst))))
			return TC_ERR_NOMEM;
		for (i = 0; i < t->nsubst[z]; i++, p += SUBST_SIZE) {
			struct tc_subst *s = &t->subst[z][i];
			int ended = 0;
			s->val = rd32(p);
			if (s->val != (TC_SUBST_BIT | i))
				return TC_ERR_BAD_SUBST;
			for (j = 0; j < TC_STR_LEN; j++) {
				s->str[j] = rd32(p + 4 + 4 * j);
				if (ended)
					continue;
				if (s->str[j] == 0)
					ended = 1;
				else if (s->str[j] < 0 || s->str[j] & TC_SUBST_BIT ||
				    s->str[j] > t->pri_count[z])
					return TC_ERR_BAD_SUBST;
			}
			/* Darwin reads a weight list until its 0; one must be there. */
			if (!ended || s->str[0] == 0)
				return TC_ERR_BAD_SUBST;
		}
	}
	if (t->nchain && !(t->chain = calloc((size_t)t->nchain, sizeof(struct tc_chain))))
		return TC_ERR_NOMEM;
	for (i = 0; i < t->nchain; i++, p += CHAIN_SIZE) {
		struct tc_chain *c = &t->chain[i];
		for (j = 0; j < TC_STR_LEN; j++)
			c->str[j] = rd32(p + 4 * j);
		for (z = 0; z < TC_WEIGHTS_MAX; z++)
			c->pri[z] = rd32(p + 4 * TC_STR_LEN + 4 * z);
		for (c->len = 0; c->len < TC_STR_LEN && c->str[c->len]; c->len++)
			if (c->str[c->len] < 0)
				return TC_ERR_BAD_CHAIN;
		if (c->len == 0)
			return TC_ERR_BAD_CHAIN;
		if (i && str_cmp(t->chain[i - 1].str, c->str) >= 0)
			return TC_ERR_UNSORTED_CHAIN;
		/* A negative chain weight means "not a chain at this level". */
		for (z = 0; z < t->ndir; z++)
			if (c->pri[z] >= 0 && (e = check_weight(t, z, c->pri[z])))
				return e;
	}
	if (t->nlarge && !(t->large = calloc((size_t)t->nlarge, sizeof(struct tc_large))))
		return TC_ERR_NOMEM;
	for (i = 0; i < t->nlarge; i++, p += LARGE_SIZE) {
		struct tc_large *l = &t->large[i];
		l->val = rd32(p);
		for (z = 0; z < TC_WEIGHTS_MAX; z++)
			l->pri[z] = rd32(p + 4 + 4 * z);
		if (l->val <= 0xff || (i && t->large[i - 1].val >= l->val))
			return TC_ERR_UNSORTED_LARGE;
		for (z = 0; z < t->ndir; z++)
			if ((e = check_weight(t, z, l->pri[z])))
				return e;
	}
	for (i = 0; i < 256; i++)
		for (z = 0; z < t->ndir; z++)
			if ((e = check_weight(t, z, t->charpri[i][z])))
				return e;
	for (z = 0; z < t->ndir; z++)
		if (!(t->dir[z] & TC_DIR_UNDEFINED) && (e = check_weight(t, z, t->undef_pri[z])))
			return e;
	return TC_OK;
}

int tc_parse(struct tc_table *t, const unsigned char *buf, size_t len, enum tc_codeset cs)
{
	int e;
	memset(t, 0, sizeof(*t));
	t->codeset = cs;
	if ((e = parse(t, buf, len)) != TC_OK)
		tc_free(t);
	return e;
}

int tc_load_file(struct tc_table *t, const char *path, enum tc_codeset cs)
{
	FILE *f = fopen(path, "rb");
	unsigned char *buf = NULL;
	size_t len = 0, cap = 0, n;
	int e;

	memset(t, 0, sizeof(*t));
	if (!f)
		return TC_ERR_OPEN;
	for (;;) {
		if (len == cap) {
			unsigned char *nb;
			cap = cap ? cap * 2 : 1 << 16;
			if (!(nb = realloc(buf, cap))) {
				free(buf);
				fclose(f);
				return TC_ERR_NOMEM;
			}
			buf = nb;
		}
		n = fread(buf + len, 1, cap - len, f);
		len += n;
		if (n == 0)
			break;
	}
	e = ferror(f) ? TC_ERR_OPEN : tc_parse(t, buf, len, cs);
	fclose(f);
	free(buf);
	return e;
}

/* ---- lookup ---------------------------------------------------------- */

/* Darwin's chain search: binary search ordered by the first character, then
 * by comparing the key's first len(entry) characters with the entry. It
 * returns the first entry it lands on, not necessarily the longest match. */
static const struct tc_chain *chain_find(const struct tc_table *t, const int32_t *key)
{
	int lo = 0, hi = t->nchain - 1;
	while (lo <= hi) {
		int mid = (lo + hi) / 2, c = 0, i;
		const struct tc_chain *e = &t->chain[mid];
		if (key[0] != e->str[0])
			c = key[0] < e->str[0] ? -1 : 1;
		else
			for (i = 0; i < e->len && !c; i++) {
				if (key[i] != e->str[i])
					c = key[i] < e->str[i] ? -1 : 1;
				else if (!key[i])
					break;
			}
		if (!c)
			return e;
		if (c > 0)
			lo = mid + 1;
		else
			hi = mid - 1;
	}
	return NULL;
}

static const struct tc_large *large_find(const struct tc_table *t, int32_t cp)
{
	int lo = 0, hi = t->nlarge - 1;
	while (lo <= hi) {
		int mid = (lo + hi) / 2;
		if (t->large[mid].val == cp)
			return &t->large[mid];
		if (t->large[mid].val < cp)
			lo = mid + 1;
		else
			hi = mid - 1;
	}
	return NULL;
}

/* One collation step at `level`: consumes *len characters (0 while a
 * pending expansion drains) and yields *pri; *pend holds the rest of an
 * expansion. */
static void lookup(const struct tc_table *t, const int32_t *s, int level,
    int *len, int32_t *pri, const int32_t **pend)
{
	const struct tc_chain *c;
	const struct tc_large *l;

	if (*pend) {
		*pri = **pend;
		(*pend)++;
		if (**pend == 0)
			*pend = NULL;
		*len = 0;
		return;
	}
	*len = 1;
	if ((c = chain_find(t, s)) && c->pri[level] >= 0) {
		*len = c->len;
		*pri = c->pri[level];
	} else if (*s >= 0 && *s <= 0xff) {
		*pri = t->charpri[*s][level];
	} else if ((l = large_find(t, *s))) {
		*pri = l->pri[level];
	} else {
		*pri = (t->dir[level] & TC_DIR_UNDEFINED) ? (*s & TC_MAX_PRI) : t->undef_pri[level];
		return; /* undefined characters never expand */
	}
	if ((*pri & TC_SUBST_BIT) && t->nsubst[level]) {
		const int32_t *w = t->subst[level][*pri & ~TC_SUBST_BIT].str;
		*pri = w[0];
		if (*pri > 0)
			*pend = w[1] ? w + 1 : NULL;
	}
}

static size_t wlen(const int32_t *s)
{
	size_t n = 0;
	while (s[n])
		n++;
	return n;
}

static int32_t *reversed(const int32_t *s)
{
	size_t n = wlen(s), i;
	int32_t *r = malloc((n + 1) * sizeof(*r));
	if (!r)
		return NULL;
	for (i = 0; i < n; i++)
		r[i] = s[n - 1 - i];
	r[n] = 0;
	return r;
}

static int wcmp(const int32_t *a, const int32_t *b)
{
	for (; *a && *a == *b; a++, b++)
		;
	return *a == *b ? 0 : (*a < *b ? -1 : 1);
}

int tc_wcscoll(const struct tc_table *t, const int32_t *a, const int32_t *b)
{
	int32_t *ra = NULL, *rb = NULL;
	int ret = wcmp(a, b), z;

	if (t->builtin_c || ret == 0)
		return ret;
	if (!*a)
		return -1;
	if (!*b)
		return 1;
	for (z = 0; z < t->ndir; z++) {
		const int32_t *w1 = a, *w2 = b, *st1 = NULL, *st2 = NULL;
		int32_t p1, p2;
		int l1, l2, v1 = 0, v2 = 0;
		if (t->dir[z] & TC_DIR_BACKWARD) {
			free(ra);
			free(rb);
			ra = reversed(a);
			rb = reversed(b);
			if (!ra || !rb) {
				errno = ENOMEM;
				goto out; /* Darwin returns the wcscmp result here */
			}
			w1 = ra;
			w2 = rb;
		}
		while (*w1 || *w2 || st1 || st2) {
			/* Darwin starts each side at 1, so an exhausted side reads
			 * as weight 1 (the generator never assigns weight 1). */
			p1 = 1;
			while (*w1 || st1) {
				lookup(t, w1, z, &l1, &p1, &st1);
				w1 += l1;
				if (p1 > 0) {
					v1++;
					break;
				}
				if (p1 < 0) {
					errno = EINVAL;
					goto out;
				}
				st1 = NULL;
			}
			p2 = 1;
			while (*w2 || st2) {
				lookup(t, w2, z, &l2, &p2, &st2);
				w2 += l2;
				if (p2 > 0) {
					v2++;
					break;
				}
				if (p2 < 0) {
					errno = EINVAL;
					goto out;
				}
				st2 = NULL;
			}
			if ((!p1 || !p2) && v1 == v2)
				break;
			if (p1 != p2) {
				ret = p1 < p2 ? -1 : 1;
				goto out;
			}
		}
		if (v1 && !v2) {
			ret = 1;
			goto out;
		}
		if (!v1 && v2) {
			ret = -1;
			goto out;
		}
	}
	ret = 0;
out:
	free(ra);
	free(rb);
	return ret;
}

/* ---- multibyte ------------------------------------------------------- */

int32_t *tc_mbs_decode(enum tc_codeset cs, const char *s)
{
	const unsigned char *p = (const unsigned char *)s;
	size_t n = strlen(s), o = 0;
	int32_t *w = malloc((n + 1) * sizeof(*w));

	if (!w)
		return NULL;
	while (*p) {
		uint32_t c = *p, min;
		int more, i;
		if (cs == TC_CODESET_BYTES || c < 0x80) {
			w[o++] = (int32_t)c;
			p++;
			continue;
		}
		if (c >= 0xc2 && c <= 0xdf) { more = 1; c &= 0x1f; min = 0x80; }
		else if (c >= 0xe0 && c <= 0xef) { more = 2; c &= 0x0f; min = 0x800; }
		else if (c >= 0xf0 && c <= 0xf4) { more = 3; c &= 0x07; min = 0x10000; }
		else goto bad;
		for (i = 1; i <= more; i++) {
			if ((p[i] & 0xc0) != 0x80)
				goto bad;
			c = c << 6 | (p[i] & 0x3f);
		}
		if (c < min || c > 0x10ffff || (c >= 0xd800 && c <= 0xdfff))
			goto bad;
		w[o++] = (int32_t)c;
		p += more + 1;
	}
	w[o] = 0;
	return w;
bad:
	free(w);
	errno = EILSEQ;
	return NULL;
}

int tc_strcoll(const struct tc_table *t, const char *a, const char *b)
{
	int32_t *wa, *wb;
	int r, se;

	if (t->builtin_c)
		return strcmp(a, b);
	wa = tc_mbs_decode(t->codeset, a);
	wb = wa ? tc_mbs_decode(t->codeset, b) : NULL;
	if (!wa || !wb) {
		se = errno;
		free(wa);
		free(wb);
		errno = se;
		return strcmp(a, b); /* Darwin falls back to byte order */
	}
	r = tc_wcscoll(t, wa, wb);
	se = errno;
	free(wa);
	free(wb);
	errno = se;
	return r;
}

/* ---- strxfrm --------------------------------------------------------- */

#define XF_SHIFT 6
#define XF_MASK 0x3f
#define XF_ZERO '0'
#define XF_SEP '.'

/* Fixed-width digits for a weight at `level`, most significant first. The
 * width is the number of 6-bit groups in pri_count[level]. */
static int xf_digits(const struct tc_table *t, int level, int32_t pri, unsigned char out[6])
{
	uint32_t v = (uint32_t)t->pri_count[level];
	int n = 0, i;
	unsigned char tmp[6];
	while (v) {
		tmp[n++] = (unsigned char)((pri & XF_MASK) + XF_ZERO);
		pri >>= XF_SHIFT;
		v >>= XF_SHIFT;
	}
	for (i = 0; i < n; i++)
		out[i] = tmp[n - 1 - i];
	return n;
}

/* Darwin's transform of a wide string; does not terminate. Returns the full
 * length wanted, or (size_t)-1 with errno set. */
static size_t xfrm_w(const struct tc_table *t, const int32_t *src, char *xf, size_t room)
{
	size_t want = 0, need = 0;
	int32_t *rev = NULL;
	int z, i, n;

	for (z = 0; z < t->ndir; z++) {
		const int32_t *s = src, *st = NULL;
		int32_t pri;
		int l;
		unsigned char d[6];
		if (z) {
			if (room) {
				*xf++ = XF_SEP;
				room--;
			}
			want++;
		}
		if (t->dir[z] & TC_DIR_BACKWARD) {
			free(rev);
			if (!(rev = reversed(src))) {
				errno = ENOMEM;
				return (size_t)-1;
			}
			s = rev;
		}
		while (*s || st) {
			lookup(t, s, z, &l, &pri, &st);
			s += l;
			if (pri <= 0) {
				if (pri < 0) {
					free(rev);
					errno = EINVAL;
					return (size_t)-1;
				}
				st = NULL;
				continue;
			}
			n = xf_digits(t, z, pri, d);
			want += (size_t)n;
			for (i = 0; i < n && room; i++, room--)
				*xf++ = (char)d[i];
			need = want; /* trailing separators without weights are dropped */
		}
	}
	free(rev);
	return need;
}

size_t tc_strxfrm(const struct tc_table *t, char *dst, const char *src, size_t len)
{
	size_t slen, xlen;
	int32_t *w = NULL;
	int se;

	if (!*src) {
		if (len)
			*dst = 0;
		return 0;
	}
	slen = strlen(src);
	if (t->builtin_c || !(w = tc_mbs_decode(t->codeset, src)) ||
	    (xlen = xfrm_w(t, w, dst, len)) == (size_t)-1)
		goto copy;
	free(w);
	if (len > xlen)
		dst[xlen] = 0;
	else if (len)
		dst[len - 1] = 0;
	return xlen;
copy:
	/* C locale, bad multibyte input or an engine error: Darwin copies the
	 * source (strlcpy) and returns its length. */
	se = errno;
	free(w);
	if (len) {
		size_t k = slen < len - 1 ? slen : len - 1;
		memcpy(dst, src, k);
		dst[k] = 0;
	}
	errno = se;
	return slen;
}
