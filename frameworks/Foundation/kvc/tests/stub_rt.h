/* TEST CONFIGURATION ONLY: helpers of the stub runtime (tests/stub_rt.c). */
#ifndef STUB_RT_H
#define STUB_RT_H
#include "tk_kvc.h"
/* ivars "name:t,name:t" with objc type characters */
Class stub_class(const char *name, Class super, const char *ivars);
int stub_addClassMethod(Class c, const char *sel, IMP imp, const char *types);
id stub_new(Class c);
void *stub_ivar(id o, const char *name);
extern char stub_last_exception[512];
extern int stub_exceptions;
extern char stub_last_unsupported[64];
extern int stub_unsupported;
#endif
