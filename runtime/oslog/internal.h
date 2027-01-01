#pragma once
#include "oslog.h"
#pragma GCC visibility push(hidden)
bool append_char(struct line *, char);
bool append_string(struct line *, const char *);
bool append_number(struct line *, uint64_t, unsigned, bool);
#pragma GCC visibility pop
