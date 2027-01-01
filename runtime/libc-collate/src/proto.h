/* Shared stdin protocol for tcoll and the Darwin host harness (original,
 * Apache-2.0). One request per line, strings as lower-case hex bytes, "-" for
 * the empty string:
 *   c HEX1 HEX2   ->  c <strcoll sign> <wcscoll sign|E>   (E: not decodable)
 *   x HEX         ->  x <strxfrm output as hex, "-" if empty> <return value>
 * Signs are -1, 0 or 1. Unknown or malformed lines print "? <line>". */
#ifndef TIROL_PROTO_H
#define TIROL_PROTO_H
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

struct proto_ops {
	int (*coll)(const char *, const char *);
	int (*wcoll)(const char *, const char *, int *ok);
	size_t (*xfrm)(char *, const char *, size_t);
};

static int proto_sign(int v) { return (v > 0) - (v < 0); }

static char *proto_unhex(const char *h, size_t n)
{
	char *s = malloc(n / 2 + 1);
	size_t i;
	if (!s)
		return NULL;
	if (n == 1 && h[0] == '-') {
		s[0] = 0;
		return s;
	}
	if (n % 2) {
		free(s);
		return NULL;
	}
	for (i = 0; i < n / 2; i++) {
		unsigned v;
		if (sscanf(h + 2 * i, "%2x", &v) != 1 || v == 0) {
			free(s);
			return NULL;
		}
		s[i] = (char)v;
	}
	s[n / 2] = 0;
	return s;
}

static int proto_run(const struct proto_ops *ops)
{
	static char line[1 << 16];
	while (fgets(line, sizeof line, stdin)) {
		char *f[3] = {0}, *save = NULL, *tok;
		int nf = 0;
		for (tok = strtok_r(line, " \r\n", &save); tok && nf < 3; tok = strtok_r(NULL, " \r\n", &save))
			f[nf++] = tok;
		if (nf == 3 && !strcmp(f[0], "c")) {
			char *a = proto_unhex(f[1], strlen(f[1])), *b = proto_unhex(f[2], strlen(f[2]));
			int ok = 1, w;
			if (!a || !b) {
				printf("? bad hex\n");
			} else {
				int c = proto_sign(ops->coll(a, b));
				w = proto_sign(ops->wcoll(a, b, &ok));
				if (ok)
					printf("c %d %d\n", c, w);
				else
					printf("c %d E\n", c);
			}
			free(a);
			free(b);
		} else if (nf == 2 && !strcmp(f[0], "x")) {
			char *a = proto_unhex(f[1], strlen(f[1]));
			if (!a) {
				printf("? bad hex\n");
			} else {
				size_t n = ops->xfrm(NULL, a, 0), m, i;
				char *buf = malloc(n + 1);
				m = ops->xfrm(buf, a, n + 1);
				printf("x ");
				if (!buf[0])
					printf("-");
				for (i = 0; buf[i]; i++)
					printf("%02x", (unsigned char)buf[i]);
				printf(" %zu\n", m);
				free(buf);
			}
			free(a);
		} else {
			printf("? %s\n", f[0] ? f[0] : "");
		}
	}
	return fflush(stdout) ? 1 : 0;
}
#endif
