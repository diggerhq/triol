/* SPDX-License-Identifier: Apache-2.0 */
#include <stdlib.h>
#include <string.h>
#include "tirol-window-client.h"

struct tirol_rect
tirol_rect_from_appkit(struct tirol_rect r, int32_t screen_height)
{
	r.y = screen_height - (r.y + r.height);
	return r;
}

struct tirol_rect
tirol_rect_to_appkit(struct tirol_rect r, int32_t screen_height)
{
	return tirol_rect_from_appkit(r, screen_height);
}

int
tirol_window_report_unsupported(FILE *out, const char *request)
{
	char what[33] = "x02_";
	const char *l = getenv("TIROL_LAUNCH_ID");
	size_t i, n = 4;
	int r;

	if (!l || l[0] < '1' || l[0] > '9' || strspn(l, "0123456789") != strlen(l) ||
	    strlen(l) > 9)
		l = "1";
	for (i = 0; request && request[i] && n < 32; i++) {
		char c = request[i];
		if (c >= 'A' && c <= 'Z')
			c = (char)(c - 'A' + 'a');
		if (!((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_'))
			c = '_';
		what[n++] = c;
	}
	what[n] = 0;
	r = fprintf(out, "T0 UNSUPPORTED %s %s\n", l, what);
	fflush(out);
	return r;
}
