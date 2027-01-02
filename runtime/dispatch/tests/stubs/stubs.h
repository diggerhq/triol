/* R02 test stand-ins: shared declarations. Apache-2.0, original code. */
#ifndef R02_STUBS_H
#define R02_STUBS_H
typedef unsigned long u64;
typedef long i64;
typedef unsigned int u32;
u64 stub_svc(i64 nr, u64 a0, u64 a1, u64 a2, u64 a3, u64 a4, u64 a5, int *err);
void stub_lock(u32 *l);
void stub_unlock(u32 *l);
__attribute__((noreturn)) void stub_unsupported(u64 id);
#endif
