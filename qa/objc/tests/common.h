/* R05 test helpers (original, Apache-2.0). */
#ifndef R5_COMMON_H
#define R5_COMMON_H
#include "tobjc.h"
/* A test is `TEST(name) { ... }`; tools/suite.py collects the names and
   generates the dispatcher. Each test prints its observations, one per line,
   with no addresses, so the output is identical on every conforming runtime. */
#define TEST(n) void t_##n(void)
#define P printf
#define S(x) sel_registerName(x)
/* +load and +initialize run before any test; they log here. */
void r5_log(const char *what);
const char *r5_logged(void);
void r5_log_reset(void);
/* Integer view of a message send, for methods that return int. */
#define MSG_I(obj, sel) ((int (*)(id, SEL))objc_msgSend)((id)(obj), (sel))
#define MSG_V(obj, sel) ((void (*)(id, SEL))objc_msgSend)((id)(obj), (sel))
#define MSG_O(obj, sel) ((id (*)(id, SEL))objc_msgSend)((id)(obj), (sel))
#endif
