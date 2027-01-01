/* Test configuration only (R03): the objc runtime calls Darling's bridge block
 * uses, standing in for R01. Implemented in ../../stub_objc.c. */
#include <string.h>
#define OBJC_HAVE_TAGGED_POINTERS 1
typedef struct objc_class *Class;
Class object_getClass(id obj);
const char *class_getName(Class cls);
_Bool _objc_isTaggedPointer(const void *ptr);
_Bool _objc_taggedPointersEnabled(void);
