#import <AppKit/NSCell.h>

@interface NSTableColumn : NSObject {
    id _identifier;
    NSCell *_dataCell;
}
- (id)initWithIdentifier:(id)identifier;
- (id)identifier;
- (void)setDataCell:(NSCell *)cell;
- (NSCell *)dataCell;
@end
