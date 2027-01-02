#pragma once
#include <sys/types.h>
__BEGIN_DECLS
int select(int, fd_set *, fd_set *, fd_set *, struct timeval *)
#ifdef _DARWIN_UNLIMITED_SELECT
__DARWIN_EXTSN(select)
#endif
;
__END_DECLS
