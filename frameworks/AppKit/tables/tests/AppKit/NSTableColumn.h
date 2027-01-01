#import "NSCell.h"
@interface NSTableColumn : NSObject {
    NSCell *cell;
}
- (NSCell *)dataCell;
@end
