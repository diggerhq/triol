/* Tirol libsystem_blocks: public interface. Original, Apache-2.0.
 * Names and signatures are the public Blocks interface (clang's Block ABI document and
 * the <Block.h> contract programs are written against); no Apple header text. */
#ifndef TIROL_BLOCK_H
#define TIROL_BLOCK_H
#ifdef __cplusplus
extern "C" {
#endif
void *_Block_copy(const void *block);
void _Block_release(const void *block);
void _Block_object_assign(void *dest, const void *object, const int flags);
void _Block_object_dispose(const void *object, const int flags);
extern void *_NSConcreteStackBlock[32];
extern void *_NSConcreteGlobalBlock[32];
#ifdef __cplusplus
}
#endif
#define Block_copy(...) ((__typeof(__VA_ARGS__))_Block_copy((const void *)(__VA_ARGS__)))
#define Block_release(...) _Block_release((const void *)(__VA_ARGS__))
#endif
