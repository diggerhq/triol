/* Tirol R01 STUB for L09 (runtime/blocks/), original. Public Blocks ABI
   entry points only; replaced by L09's headers when that lands. */
#ifndef _TIROL_STUB_BLOCK_H
#define _TIROL_STUB_BLOCK_H
#ifdef __cplusplus
extern "C" {
#endif
void *_Block_copy(const void *);
void _Block_release(const void *);
void _Block_object_assign(void *, const void *, const int);
void _Block_object_dispose(const void *, const int);
extern void *_NSConcreteGlobalBlock[32];
extern void *_NSConcreteStackBlock[32];
#ifdef __cplusplus
}
#endif
#define Block_copy(...) ((__typeof(__VA_ARGS__))_Block_copy((const void *)(__VA_ARGS__)))
#define Block_release(...) _Block_release((const void *)(__VA_ARGS__))
#endif
