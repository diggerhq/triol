#pragma once
#include <sys/_types/_uuid_t.h>
#include <sys/_types/_timespec.h>
__BEGIN_DECLS
int gethostuuid(uuid_t, const struct timespec *);
__END_DECLS
