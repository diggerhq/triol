#pragma once
#include <sys/cdefs.h>
#include <sys/_types/_size_t.h>
#include <sys/_types/_va_list.h>
__BEGIN_DECLS
int snprintf(char *, size_t, const char *, ...) __printflike(3,4);
int vsnprintf(char *, size_t, const char *, va_list) __printflike(3,0);
__END_DECLS
