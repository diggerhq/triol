/* TEST STUB for N02 (frameworks/Foundation/core): a refcounted object with a
 * name, enough for NSObject retain/release and NSString-like labels. */
#ifndef N03_STUB_CORE_H
#define N03_STUB_CORE_H
typedef struct sc_obj { int refs; int deallocs; const char *label; } sc_obj;
void sc_install(void);          /* sets trl object hooks */
int sc_refs(const sc_obj *o);
#endif
