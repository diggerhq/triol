/* Classes shared by several test files (original, Apache-2.0). */
#ifndef R5_CLASSES_H
#define R5_CLASSES_H
#include "common.h"
/* Counts -dealloc calls; tests read it to see when an object died. */
extern int r5_deallocs;
/* Counts -copyWithZone: calls. */
extern int r5_copies;
@interface R5Obj : NSObject { @public int tag; }
+ (id)withTag:(int)t;          /* +1 (MRC: caller releases) */
+ (id)make:(int)t;             /* +0, autoreleased (the ARC convention) */
- (id)copyWithZone:(void *)zone;
- (int)tag;
@end
#endif
