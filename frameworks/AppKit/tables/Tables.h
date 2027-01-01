#import <AppKit/NSControl.h>
#import <AppKit/NSCell.h>

@class NSTableView, NSTableColumn, NSArray;

// Supplied by the guest adapter. It must terminate via the T0 failure path.
extern void TirolTablesUnsupported(const char *reason) __attribute__((noreturn));

@interface NSClipView : NSView {
    NSView *_document;
}
- (void)setDocumentView:(NSView *)view;
- (NSView *)documentView;
- (NSRect)documentVisibleRect;
- (void)scrollToPoint:(NSPoint)point;
@end

@interface NSScrollView : NSView {
    NSClipView *_clip;
}
- (NSClipView *)contentView;
- (void)setDocumentView:(NSView *)view;
- (NSView *)documentView;
- (NSRect)documentVisibleRect;
// Local geometry for the vertical overlay, in flipped viewport coordinates.
- (NSRect)tirolThumbRect;
@end

@protocol NSTableViewDataSource
- (NSInteger)numberOfRowsInTableView:(NSTableView *)table;
@optional
- (id)tableView:(NSTableView *)table objectValueForTableColumn:(NSTableColumn *)column
            row:(NSInteger)row;
- (void)tableView:(NSTableView *)table setObjectValue:(id)value
   forTableColumn:(NSTableColumn *)column row:(NSInteger)row;
- (void)tableView:(NSTableView *)table sortDescriptorsDidChange:(NSArray *)old;
@end

@protocol NSTableViewDelegate
- (NSView *)tableView:(NSTableView *)table viewForTableColumn:(NSTableColumn *)column
                  row:(NSInteger)row;
@end

@interface NSTableView : NSControl {
    id<NSTableViewDataSource> _source;
    id<NSTableViewDelegate> _provider;
    NSTableColumn *_column;
    NSArray *_sort;
    NSInteger _count;
    CGFloat _height;
}
- (void)setDataSource:(id<NSTableViewDataSource>)source;
- (void)setDelegate:(id<NSTableViewDelegate>)provider;
- (void)addTableColumn:(NSTableColumn *)column;
- (void)setRowHeight:(CGFloat)height;
- (CGFloat)rowHeight;
- (NSInteger)numberOfRows;
- (void)reloadData;
- (NSRange)rowsInRect:(NSRect)rect;
- (NSRect)rectOfRow:(NSInteger)row;
- (void)scrollRowToVisible:(NSInteger)row;
- (NSCell *)preparedCellAtColumn:(NSInteger)column row:(NSInteger)row;
- (NSView *)viewAtColumn:(NSInteger)column row:(NSInteger)row makeIfNecessary:(BOOL)make;
- (NSArray *)sortDescriptors;
- (void)setSortDescriptors:(NSArray *)descriptors;
- (void)tirolCommitValue:(id)value atRow:(NSInteger)row;
@end
