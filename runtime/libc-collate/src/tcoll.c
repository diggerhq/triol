/* tcoll: drive the Tirol collate engine over the proto.h protocol
 * (original, Apache-2.0).
 *   tcoll FILE CODESET     load LC_COLLATE FILE (CODESET utf8 or bytes)
 *   tcoll --builtin-c      Darwin's built-in C/POSIX collation (no file)
 * A load failure prints "REJECT <error name>" and exits 1. */
#include "tcollate.h"
#include "proto.h"

static struct tc_table T;

static int coll(const char *a, const char *b) { return tc_strcoll(&T, a, b); }
static size_t xfrm(char *d, const char *s, size_t n) { return tc_strxfrm(&T, d, s, n); }
static int wcoll(const char *a, const char *b, int *ok)
{
	int32_t *wa = tc_mbs_decode(T.codeset, a), *wb = tc_mbs_decode(T.codeset, b);
	int r = 0;
	*ok = wa && wb;
	if (*ok)
		r = tc_wcscoll(&T, wa, wb);
	free(wa);
	free(wb);
	return r;
}

int main(int argc, char **argv)
{
	static const struct proto_ops ops = { coll, wcoll, xfrm };
	int e, rc;
	if (argc == 2 && !strcmp(argv[1], "--builtin-c")) {
		tc_builtin_c(&T);
	} else if (argc == 3 && (!strcmp(argv[2], "utf8") || !strcmp(argv[2], "bytes"))) {
		e = tc_load_file(&T, argv[1], !strcmp(argv[2], "utf8") ? TC_CODESET_UTF8 : TC_CODESET_BYTES);
		if (e) {
			printf("REJECT %s\n", tc_err_name(e));
			return 1;
		}
	} else {
		fprintf(stderr, "usage: tcoll FILE utf8|bytes | tcoll --builtin-c\n");
		return 2;
	}
	printf("LOADED\n");
	fflush(stdout);
	rc = proto_run(&ops);
	tc_free(&T);
	return rc;
}
